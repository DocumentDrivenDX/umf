# SPDX-License-Identifier: MIT OR Apache-2.0
"""Authenticated effect receipts; historical business rows are never stored."""
from __future__ import annotations

import hashlib
import hmac
import json
import re

from umf import rust_outcome_values

from .operation_values import canonical, loads
from .session_policy import SessionError

_VERSION='umf.table-outcome/0.1'
_SUBJECT_VERSION='umf.table-outcome/0.2'
_EFFECT_FRAME_PROFILE='umf-r6-outcome-effect-frame/0.1.0'
_HEX=re.compile('[a-f0-9]{64}')


def _hmac_sha256(secret, message):
    """Use the admitted Rust primitive while preserving hmac.new key errors."""
    if isinstance(secret, bytearray):
        # Match the buffer-based bytearray handling in hmac.new without
        # dispatching a subclass's overridable __bytes__ method.
        secret = memoryview(secret).tobytes()
    elif not isinstance(secret, bytes):
        # Preserve the predecessor's precise bytes/bytearray admission and
        # exception text. This call occurs only after the original preimage
        # has been prepared, matching hmac.new's former position in the flow.
        hmac.new(secret, message, hashlib.sha256)
    return rust_outcome_values.hmac_sha256(secret, message)


def outcome_invocation(secret, value, owner):
    """Keep historical input fingerprints opaque to native receipt readers."""
    message=_version(owner).encode()+b'\0invocation\0'+canonical(value).encode('utf-8')
    return _hmac_sha256(secret, message).hex()


def _version(owner):
    """`owner` is the native principal's number, or `(kind, subject)` on the signed-identity
    profile, whose rows belong to the signed subject (CONTRACT-087 Saved results)."""
    return _VERSION if type(owner) is int else _SUBJECT_VERSION


def outcome_slot(identity, owner, context, operation, key):
    if type(key) is not str or not 1<=len(key.encode('utf-8'))<=256 or '\0' in key:
        raise SessionError('outcome key must contain1..256 UTF8 bytes')
    # The slot is independent of secret rotation, inputs and deployment. A
    # changed verifier or invocation must refuse the occupied slot, never miss
    # it and execute a second write. Native current-role RLS protects its scope.
    if type(owner) is int:
        slot_value=[_VERSION,context['schema'],context['module'],identity.kind,
                    identity.subject,owner,operation,key]
    elif owner==(identity.kind,identity.subject):
        slot_value=[_SUBJECT_VERSION,context['schema'],context['module'],identity.kind,
                    identity.subject,operation,key]
    else:
        raise SessionError('outcome owner differs from the identity')
    return rust_outcome_values.slot_sha256(canonical(slot_value).encode('utf-8')).hex()


def _signature(secret, owner, key_digest, row):
    if type(secret) is not bytes or len(secret)<32:
        raise ValueError('outcome root secret requires at least256 bits')
    version=_version(owner)
    key=_hmac_sha256(secret,version.encode()+b'\0receipt-authentication')
    holder={'principalOid':owner} if type(owner) is int else {'subjectKind':owner[0],'subject':owner[1]}
    body={'version':version,**holder,'keyDigest':key_digest,
          **{k:row[k] for k in ('invocationDigest','scopeDigest','payload')}}
    return _hmac_sha256(key,canonical(body).encode('utf-8')).hex()


def outcome_record(secret, owner, key_digest, metadata, effects, response):
    payload={'version':_version(owner),**metadata,'effects':[{'integerToken':str(n)} for n in effects],
             'responseDigest':_hmac_sha256(secret,_version(owner).encode()+b'\0response\0'+canonical(response).encode('utf-8')).hex()}
    row={'invocationDigest':metadata['invocationDigest'],'scopeDigest':metadata['scopeDigest'],
         'payload':canonical(payload)}
    if len(row['payload'].encode('utf-8'))>131072:
        raise SessionError('outcome receipt capacity exceeded')
    row['signature']=_signature(secret,owner,key_digest,row)
    return row


def outcome_from_record(secret, owner, key_digest, stored, metadata, *, items, max_rows):
    if type(stored) not in (tuple,list) or len(stored)!=4 or any(type(v) is not str for v in stored):
        raise SessionError('stored outcome is invalid')
    invocation,scope,payload,signature=stored
    if (any(_HEX.fullmatch(v) is None for v in (invocation,scope,signature))
            or len(payload.encode('utf-8'))>131072):
        raise SessionError('stored outcome is invalid')
    row={'invocationDigest':invocation,'scopeDigest':scope,'payload':payload}
    expected_signature=_signature(secret,owner,key_digest,row)
    if not rust_outcome_values.signature_matches(bytes.fromhex(signature),bytes.fromhex(expected_signature)):
        raise SessionError('stored outcome cannot be authenticated')
    value=loads(payload)
    expected={'version':_version(owner),**metadata}
    if (type(value) is not dict or set(value)!={*expected,'effects','responseDigest'}
            or any(value.get(k)!=v for k,v in expected.items())
            or invocation!=metadata['invocationDigest'] or scope!=metadata['scopeDigest']):
        raise SessionError('stored outcome differs from this invocation or authority')
    effects=value['effects']
    if (type(value['responseDigest']) is not str or _HEX.fullmatch(value['responseDigest']) is None
            or type(effects) is not list or len(effects)!=items):
        raise SessionError('stored outcome is invalid')
    for count in effects:
        if (type(count) is not dict or set(count)!={'integerToken'} or type(count['integerToken']) is not str
                or re.fullmatch('0|[1-9][0-9]{0,4}',count['integerToken']) is None
                or int(count['integerToken'])>max_rows):
            raise SessionError('stored outcome count differs from the declared bound')
    return value


def _outcome_effect_frame_admit_rust(value, items, max_rows):
    """Opt-in effect-frame rule; call only after auth, loads, and metadata checks.

    This profile accepts only exact JSON built-ins with no container aliases,
    finite floats, UTF-8 scalar strings, and signed/unsigned 64-bit integers.
    It intentionally refuses values outside that carrier instead of falling
    back to Python. HMAC, canonicalization, parsing, and metadata equality stay
    in their predecessor stages.
    """
    if type(items) is not int or type(max_rows) is not int or not (0 <= items <= 2**63 - 1) or not (0 <= max_rows <= 2**63 - 1):
        raise SessionError('native outcome effect-frame profile refuses non-exact integer bounds')

    pending=[value]
    seen=set()
    while pending:
        item=pending.pop()
        kind=type(item)
        if kind is dict:
            identity=id(item)
            if identity in seen:
                raise SessionError('native outcome effect-frame profile refuses repeated/cyclic JSON containers')
            seen.add(identity)
            for key,child in item.items():
                if type(key) is not str:
                    raise SessionError('native outcome effect-frame profile requires exact JSON object keys')
                try:key.encode('utf-8')
                except UnicodeEncodeError:raise SessionError('native outcome effect-frame profile requires Unicode scalar strings') from None
                pending.extend((key,child))
        elif kind is list:
            identity=id(item)
            if identity in seen:
                raise SessionError('native outcome effect-frame profile refuses repeated/cyclic JSON containers')
            seen.add(identity)
            pending.extend(item)
        elif kind is str:
            try:item.encode('utf-8')
            except UnicodeEncodeError:raise SessionError('native outcome effect-frame profile requires Unicode scalar strings') from None
        elif kind is int:
            if not -(2**63) <= item <= 2**64-1:
                raise SessionError('native outcome effect-frame profile refuses out-of-range JSON integers')
        elif kind is float:
            if item != item or item in (float('inf'),float('-inf')):  # noqa: PLR0124 - self-inequality detects NaN without coercion.
                raise SessionError('native outcome effect-frame profile refuses non-finite JSON numbers')
        elif kind not in (bool,) and item is not None:
            raise SessionError('native outcome effect-frame profile refuses non-JSON values')
    try:
        text=json.dumps(value,ensure_ascii=False,separators=(',',':'),allow_nan=False)
    except (RecursionError,ValueError,TypeError,UnicodeError):
        raise SessionError('native outcome effect-frame profile cannot encode exact JSON data') from None
    try:
        version=rust_outcome_values.effect_frame_profile_version()
    except (AttributeError,ImportError) as error:
        raise SessionError('native outcome effect-frame capability unavailable') from error
    if version!=_EFFECT_FRAME_PROFILE:
        raise SessionError('native outcome effect-frame capability profile mismatch')
    try:
        result=rust_outcome_values.effect_frame_admission(text,items,max_rows,_EFFECT_FRAME_PROFILE)
    except (AttributeError,ImportError) as error:
        raise SessionError('native outcome effect-frame capability unavailable') from error
    if type(result) is not str or result not in ('admitted','invalid_receipt','count_differs_from_bound'):
        raise SessionError('native outcome effect-frame capability returned an invalid result')
    if result=='invalid_receipt':
        raise SessionError('stored outcome is invalid')
    if result=='count_differs_from_bound':
        raise SessionError('stored outcome count differs from the declared bound')
