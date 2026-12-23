/*
 * Copyright Amazon.com, Inc. or its affiliates. All Rights Reserved.
 * SPDX-License-Identifier: Apache-2.0
 */
package software.amazon.smithy.model.selector;

import java.util.ArrayList;
import java.util.Collection;
import java.util.Collections;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import java.util.function.Consumer;
import java.util.stream.Collectors;
import java.util.stream.Stream;
import software.amazon.smithy.model.Model;
import software.amazon.smithy.model.shapes.Shape;

final class WrappedSelector implements Selector {

    private static final int PARALLEL_THRESHOLD = 10000;

    private final String expression;
    private final InternalSelector delegate;
    private final List<InternalSelector> roots;
    private final Map<String, Integer> variableIndices;

    WrappedSelector(
            String expression,
            List<InternalSelector> selectors,
            List<InternalSelector> roots,
            Map<String, Integer> variableIndices
    ) {
        this.expression = expression;
        this.roots = roots;
        this.variableIndices = Collections.unmodifiableMap(variableIndices);
        this.delegate = AndSelector.of(selectors);
    }

    @Override
    public String toString() {
        return expression;
    }

    @Override
    public boolean equals(Object other) {
        return other instanceof Selector && toString().equals(other.toString());
    }

    @Override
    public int hashCode() {
        return expression.hashCode();
    }

    @Override
    public Set<Shape> select(Model model) {
        return select(model, StartingContext.DEFAULT);
    }

    @Override
    public Set<Shape> select(Model model, StartingContext startingContext) {
        Collection<? extends Shape> startingShapes = getStartingShapes(model, startingContext);

        if (isParallel(startingShapes)) {
            return shapes(model, startingContext).collect(Collectors.toSet());
        } else {
            Set<Shape> result = new HashSet<>();
            pushShapes(model, startingShapes, (ctx, s) -> {
                result.add(s);
                return InternalSelector.Response.CONTINUE;
            });
            return result;
        }
    }

    private Collection<? extends Shape> getStartingShapes(Model model, StartingContext startingContext) {
        Collection<? extends Shape> startingShapes = startingContext.getStartingShapes();
        return startingShapes == null ? delegate.getStartingShapes(model) : startingShapes;
    }

    private boolean isParallel(Collection<? extends Shape> startingShapes) {
        return startingShapes.size() >= PARALLEL_THRESHOLD;
    }

    @Override
    public boolean isOutputSubsetOfInput() {
        return delegate.isOutputSubsetOfInput();
    }

    @Override
    public void consumeMatches(Model model, Consumer<ShapeMatch> shapeMatchConsumer) {
        consumeMatches(model, StartingContext.DEFAULT, shapeMatchConsumer);
    }

    @Override
    public void consumeMatches(Model model, StartingContext context, Consumer<ShapeMatch> shapeMatchConsumer) {
        Collection<? extends Shape> startingShapes = getStartingShapes(model, context);
        pushShapes(model, startingShapes, (ctx, s) -> {
            shapeMatchConsumer.accept(new ShapeMatch(s, ctx.getVars()));
            return InternalSelector.Response.CONTINUE;
        });
    }

    @Override
    public Stream<Shape> shapes(Model model, StartingContext startingContext) {
        Collection<? extends Shape> startingShapes = getStartingShapes(model, startingContext);
        List<Set<Shape>> computedRoots = computeRoots(model);
        return streamStartingShapes(startingShapes).flatMap(shape -> {
            Context context = new Context(model, null, computedRoots, variableIndices);
            return delegate.pushResultsToCollection(context, shape, new ArrayList<>()).stream();
        });
    }

    @Override
    public Stream<ShapeMatch> matches(Model model, StartingContext startingContext) {
        Collection<? extends Shape> startingShapes = getStartingShapes(model, startingContext);
        List<Set<Shape>> computedRoots = computeRoots(model);
        return streamStartingShapes(startingShapes).flatMap(shape -> {
            List<ShapeMatch> result = new ArrayList<>();
            delegate.push(new Context(model, null, computedRoots, variableIndices), shape, (ctx, s) -> {
                result.add(new ShapeMatch(s, ctx.getVars()));
                return InternalSelector.Response.CONTINUE;
            });
            return result.stream();
        });
    }

    private Stream<? extends Shape> streamStartingShapes(Collection<? extends Shape> startingShapes) {
        return isParallel(startingShapes) ? startingShapes.stream() : startingShapes.stream();
    }

    private List<Set<Shape>> computeRoots(Model model) {
        List<Set<Shape>> rootResults = new ArrayList<>(roots.size());
        for (InternalSelector selector : roots) {
            Set<Shape> result = evalRoot(model, selector, rootResults);
            rootResults.add(result);
        }
        return rootResults;
    }

    private Set<Shape> evalRoot(
            Model model,
            InternalSelector selector,
            List<Set<Shape>> results
    ) {
        Collection<? extends Shape> shapesToEmit = selector.getStartingShapes(model);
        Context isolatedContext = new Context(model, null, results, variableIndices);
        Set<Shape> captures = new HashSet<>();
        for (Shape rootShape : shapesToEmit) {
            isolatedContext.clearVariables();
            selector.push(isolatedContext, rootShape, (c, s) -> {
                captures.add(s);
                return InternalSelector.Response.CONTINUE;
            });
        }

        return captures;
    }

    private void pushShapes(
            Model model,
            Collection<? extends Shape> startingShapes,
            InternalSelector.Receiver acceptor
    ) {
        Objects.requireNonNull(startingShapes);
        Context context = new Context(model, null, computeRoots(model), variableIndices);

        if (delegate.isInputShapeIndependent() && !startingShapes.isEmpty()) {
            delegate.push(context, startingShapes.iterator().next(), acceptor);
            return;
        }

        for (Shape shape : startingShapes) {
            context.clearVariables();
            delegate.push(context, shape, acceptor);
        }
    }
}
