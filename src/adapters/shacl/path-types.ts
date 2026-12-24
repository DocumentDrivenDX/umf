// SPDX-License-Identifier: MIT OR Apache-2.0
export type ShaclPath=
 | {kind:'predicate';iri:string}
 | {kind:'sequence'|'alternative';paths:ShaclPath[]}
 | {kind:'inverse'|'zeroOrMore'|'oneOrMore'|'zeroOrOne';path:ShaclPath};
