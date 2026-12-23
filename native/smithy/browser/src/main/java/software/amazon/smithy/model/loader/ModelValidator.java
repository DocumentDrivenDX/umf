/*
 * Copyright Amazon.com, Inc. or its affiliates. All Rights Reserved.
 * SPDX-License-Identifier: Apache-2.0
 */
package software.amazon.smithy.model.loader;

import java.util.ArrayList;
import java.util.Collection;
import java.util.Collections;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.function.Consumer;
import java.util.stream.Collectors;
import java.util.stream.Stream;
import software.amazon.smithy.model.Model;
import software.amazon.smithy.model.SourceLocation;
import software.amazon.smithy.model.validation.Severity;
import software.amazon.smithy.model.validation.ValidatedResult;
import software.amazon.smithy.model.validation.ValidationEvent;
import software.amazon.smithy.model.validation.ValidationEventDecorator;
import software.amazon.smithy.model.validation.ValidationUtils;
import software.amazon.smithy.model.validation.Validator;
import software.amazon.smithy.model.validation.ValidatorFactory;
import software.amazon.smithy.model.validation.suppressions.ModelBasedEventDecorator;
import software.amazon.smithy.model.validation.validators.ResourceCycleValidator;
import software.amazon.smithy.model.validation.validators.TargetValidator;
import software.amazon.smithy.utils.BuilderRef;
import software.amazon.smithy.utils.ListUtils;
import software.amazon.smithy.utils.MapUtils;
import software.amazon.smithy.utils.SmithyBuilder;

final class ModelValidator implements Validator {

    private static final class LazyValidatorFactoryHolder {
        static final ValidatorFactory INSTANCE = ValidatorFactory.createServiceFactory(
                ModelAssembler.class.getClassLoader());
    }

    private static final Map<Class<?>, Validator> CORRECTNESS_VALIDATORS = MapUtils.of(
            TargetValidator.class,
            new TargetValidator(),
            ResourceCycleValidator.class,
            new ResourceCycleValidator());

    private final ValidatorFactory validatorFactory;
    private final List<ValidationEvent> events;
    private final List<Validator> validators;
    private final List<Validator> criticalValidators;
    private final ValidationEventDecorator validationEventDecorator;
    private final Consumer<ValidationEvent> eventListener;
    private final boolean legacyValidationMode;

    ModelValidator(Builder builder) {
        this.validatorFactory = builder.validatorFactory;
        this.eventListener = builder.eventListener;
        this.validationEventDecorator = builder.validationEventDecorator;
        this.events = builder.includeEvents.copy();
        this.validators = builder.validators.copy();
        this.criticalValidators = builder.criticalValidators.copy();
        this.legacyValidationMode = builder.legacyValidationMode;
    }

    @Override
    public List<ValidationEvent> validate(Model model) {
        return new LoadedModelValidator(model, this).validate();
    }

    static Builder builder() {
        return new Builder();
    }

    static ValidatorFactory defaultValidationFactory() {
        return LazyValidatorFactoryHolder.INSTANCE;
    }

    static final class Builder implements SmithyBuilder<ModelValidator> {

        private final BuilderRef<List<Validator>> validators = BuilderRef.forList();
        private final BuilderRef<List<Validator>> criticalValidators = BuilderRef.forList();
        private final BuilderRef<List<ValidationEvent>> includeEvents = BuilderRef.forList();
        private ValidatorFactory validatorFactory = LazyValidatorFactoryHolder.INSTANCE;
        private Consumer<ValidationEvent> eventListener = event -> {};
        private ValidationEventDecorator validationEventDecorator;
        private boolean legacyValidationMode = false;

        private Builder() {}

        public Builder addValidators(Collection<? extends Validator> validators) {
            for (Validator validator : validators) {
                addValidator(validator);
            }
            return this;
        }

        public Builder addValidator(Validator validator) {
            if (!CORRECTNESS_VALIDATORS.containsKey(validator.getClass())) {
                if (ValidationUtils.isCriticalValidator(validator.getClass())) {
                    criticalValidators.get().add(validator);
                } else {
                    validators.get().add(validator);
                }
            }
            return this;
        }

        public Builder validatorFactory(
                ValidatorFactory validatorFactory,
                ValidationEventDecorator validationEventDecorator
        ) {
            this.validatorFactory = Objects.requireNonNull(validatorFactory);
            this.validationEventDecorator = validationEventDecorator;
            return this;
        }

        public Builder eventListener(Consumer<ValidationEvent> eventListener) {
            this.eventListener = Objects.requireNonNull(eventListener);
            return this;
        }

        public Builder includeEvents(List<ValidationEvent> events) {
            this.includeEvents.get().addAll(events);
            return this;
        }

        public Builder legacyValidationMode(boolean legacyValidationMode) {
            this.legacyValidationMode = legacyValidationMode;
            return this;
        }

        @Override
        public ModelValidator build() {
            addValidators(validatorFactory.loadBuiltinValidators());
            return new ModelValidator(this);
        }
    }

    private static final class LoadedModelValidator {

        private final Model model;
        private final List<Validator> validators;
        private final List<Validator> criticalValidators;
        private final List<ValidationEvent> events = new ArrayList<>();
        private final ValidationEventDecorator validationEventDecorator;
        private final Consumer<ValidationEvent> eventListener;
        private final boolean legacyValidationMode;

        private LoadedModelValidator(Model model, ModelValidator validator) {
            this.model = model;
            this.eventListener = validator.eventListener;
            this.validators = new ArrayList<>(validator.validators);
            this.criticalValidators = Collections.unmodifiableList(validator.criticalValidators);
            this.legacyValidationMode = validator.legacyValidationMode;

            ModelBasedEventDecorator modelBasedEventDecorator = new ModelBasedEventDecorator();
            ValidatedResult<ValidationEventDecorator> result = modelBasedEventDecorator.createDecorator(model);
            this.validationEventDecorator = result.getResult()
                    .map(decorator -> ValidationEventDecorator.compose(
                            ListUtils.of(decorator, validator.validationEventDecorator)))
                    .orElse(validator.validationEventDecorator);

            for (ValidationEvent event : result.getValidationEvents()) {
                if (validationEventDecorator.canDecorate(event)) {
                    event = validationEventDecorator.decorate(event);
                }
                events.add(event);
            }

            for (ValidationEvent event : validator.events) {
                pushEvent(event);
            }

            loadModelValidators(validator.validatorFactory);
        }

        private void loadModelValidators(ValidatorFactory validatorFactory) {
            ValidatedResult<List<ValidatorDefinition>> loaded = ValidationLoader
                    .loadValidators(model.getMetadata());
            pushEvents(loaded.getValidationEvents());
            List<ValidatorDefinition> definitions = loaded.getResult().orElseGet(Collections::emptyList);
            ValidatorFromDefinitionFactory factory = new ValidatorFromDefinitionFactory(validatorFactory);

            for (ValidatorDefinition val : definitions) {
                ValidatedResult<Validator> result = factory.loadValidator(val);
                result.getResult().ifPresent(validators::add);
                pushEvents(result.getValidationEvents());
                if (result.getValidationEvents().isEmpty() && !result.getResult().isPresent()) {
                    ValidationEvent event = unknownValidatorError(val.name, val.sourceLocation);
                    pushEvent(event);
                }
            }
        }

        private static ValidationEvent unknownValidatorError(String name, SourceLocation location) {
            return ValidationEvent.builder()
                    .id("UnknownValidator_" + name)
                    .severity(Severity.WARNING)
                    .sourceLocation(location)
                    .message("Unable to locate a validator named `" + name + "`")
                    .build();
        }

        private void pushEvents(List<ValidationEvent> source) {
            for (ValidationEvent event : source) {
                pushEvent(event);
            }
        }

        private void pushEvent(ValidationEvent event) {
            events.add(updateAndEmitEvent(event));
        }

        private ValidationEvent updateAndEmitEvent(ValidationEvent event) {
            if (validationEventDecorator.canDecorate(event)) {
                event = validationEventDecorator.decorate(event);
            }
            eventListener.accept(event);
            return event;
        }

        private List<ValidationEvent> validate() {
            events.addAll(streamEvents(CORRECTNESS_VALIDATORS.values().stream()));
            if (LoaderUtils.containsErrorEvents(events)) {
                return events;
            }

            events.addAll(streamEvents(criticalValidators.stream()));

            if (!legacyValidationMode && LoaderUtils.containsErrorEvents(events)) {
                return events;
            }

            events.addAll(streamEvents(validators.stream()));
            return events;
        }

        private List<ValidationEvent> streamEvents(Stream<Validator> validators) {
            return validators
                    .flatMap(validator -> validator.validate(model).stream())
                    .filter(this::filterPrelude)
                    .map(this::updateAndEmitEvent)
                    .collect(Collectors.toList());
        }

        private boolean filterPrelude(ValidationEvent event) {
            return event.getSeverity() == Severity.ERROR || !event.getShapeId()
                    .filter(Prelude::isPreludeShape)
                    .isPresent();
        }
    }
}
