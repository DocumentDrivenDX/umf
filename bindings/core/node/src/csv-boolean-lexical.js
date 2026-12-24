// SPDX-License-Identifier: MIT OR Apache-2.0
/** Opt-in CONTRACT-053 source-token conversion over the shared Rust request route. */
export function createCsvBooleanLexicalOperations(invoke) {
  return Object.freeze({
    validateCsvBooleanLexical(source, request) {
      return invoke('model/validateCsvBooleanLexical', {source, csvRequest: request});
    },
    verifyCsvBooleanLexical(receipt, source, request) {
      const preparedReceipt = invoke('model/prepareCsvBooleanLexicalVerification', {receipt});
      return invoke('model/finishCsvBooleanLexicalVerification', {preparedReceipt, source, csvRequest: request});
    },
  });
}
