# SPDX-License-Identifier: MIT OR Apache-2.0
from __future__ import annotations

from contextlib import AbstractContextManager
from typing import Any, Protocol, runtime_checkable

_CAPABILITY_SEAL = object()


class _OpaqueCapability:
    __slots__ = ('__issuer', '__kind')

    def __init__(self, seal: object, issuer: object, kind: str):
        if seal is not _CAPABILITY_SEAL or issuer is None or type(kind) is not str:
            raise TypeError('capability handles are issued by a trusted provider')
        object.__setattr__(self, '_OpaqueCapability__issuer', issuer)
        object.__setattr__(self, '_OpaqueCapability__kind', kind)

    def __setattr__(self, name: str, value: object) -> None:
        raise AttributeError('opaque capabilities are immutable')

    def __reduce_ex__(self, protocol: int):
        raise TypeError('opaque capabilities cannot be serialized')

    def _issued_by(self, issuer: object, kind: str) -> bool:
        return (self.__issuer is issuer and self.__kind == kind
                and type(self) is not _OpaqueCapability)

    def __repr__(self) -> str:
        return f'<{type(self).__name__} opaque>'


class TargetCustody(_OpaqueCapability):
    pass


class OwnerEnrollmentRequest(_OpaqueCapability):
    pass


class TargetReservation(_OpaqueCapability):
    pass


class GenerationEnrollment(_OpaqueCapability):
    pass


class EpochProvisionRequest(_OpaqueCapability):
    pass


class EpochProvisionReservation(_OpaqueCapability):
    pass


class PreparedGenerationEpoch(_OpaqueCapability):
    pass


class GenerationIngressRequest(_OpaqueCapability):
    pass


class GenerationTransition(_OpaqueCapability):
    pass


class GenerationFenceReceipt(_OpaqueCapability):
    pass


class GenerationAdmission(_OpaqueCapability):
    pass


class GenerationObservation(Protocol):
    pass


@runtime_checkable
class GenerationIngressLease(Protocol):
    def observe(self) -> GenerationObservation: ...

    def fence_and_retire(self, deadline: object) -> GenerationFenceReceipt: ...

    def require_fenced(self, native_phase_connection: Any,
                       catalog_side: str) -> None: ...

    def record_phase(self, native_phase_connection: Any,
                     verified_phase_receipt: object) -> None: ...

    def record_publication(self, native_final_connection: Any,
                           verified_reference: object) -> None: ...


@runtime_checkable
class GenerationIngressProvider(Protocol):
    @property
    def provider_id(self) -> str: ...

    def enroll_installation(self, enrollment_request: object,
                            enrollment_approval: object) -> GenerationEnrollment: ...

    def prepare_epoch_provision_request(
            self, enrollment: GenerationEnrollment, closed_request: object,
            provisioning_approval: object) -> EpochProvisionRequest: ...

    def provision_disabled_epoch(self, enrollment: GenerationEnrollment,
                                 provision_request: EpochProvisionRequest,
                                 reservation: EpochProvisionReservation,
                                 provisioning_approval: object) -> PreparedGenerationEpoch: ...

    def transition_request(self, plan_request: object,
                           enrollment: GenerationEnrollment,
                           prepared_epoch: PreparedGenerationEpoch,
                           plan_approval: object) -> GenerationIngressRequest: ...

    def prepare_transition(self, request: GenerationIngressRequest,
                           enrollment: GenerationEnrollment,
                           ingress_approval: object) -> GenerationTransition: ...

    def acquire(self, transition: GenerationTransition) -> AbstractContextManager[GenerationIngressLease]: ...

    def admit(self, authenticated_subject: object, expected_reference: object,
              purpose: str) -> GenerationAdmission: ...


@runtime_checkable
class TargetCustodian(Protocol):
    @property
    def custodian_id(self) -> str: ...

    def register_target(self, owner_enrollment: OwnerEnrollmentRequest) -> TargetCustody: ...

    def reserve_epoch_provision(
            self, request: EpochProvisionRequest,
            provisioning_approval: object) -> EpochProvisionReservation: ...

    def observe_epoch_provision(
            self, target: TargetCustody,
            reservation: EpochProvisionReservation) -> GenerationObservation: ...

    def confirm_epoch_provision(
            self, reservation: EpochProvisionReservation,
            native_receipt: object) -> GenerationObservation: ...

    def reserve_transition(self, request: GenerationIngressRequest,
                           ingress_approval: object) -> TargetReservation: ...

    def observe(self, target: TargetCustody) -> GenerationObservation: ...

    def confirm_transition(self, reservation: TargetReservation,
                           native_receipt: object) -> GenerationObservation: ...
