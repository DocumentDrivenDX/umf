// SPDX-License-Identifier: MIT OR Apache-2.0
export function createCompactDatasetValueOperations(invoke) {
  return Object.freeze({
    validateCoreDatasetValuesCompact(source, input) {
      return invoke('model/validateCoreDatasetValuesCompact', {source, input});
    },
    verifyCoreDatasetValuesCompact(receipt, current, expectedInput) {
      const preparedReceipt = invoke('model/prepareCoreDatasetValuesCompactVerification', {receipt});
      return invoke('model/verifyCoreDatasetValuesCompact', {receipt: preparedReceipt, current, expectedInput});
    },
  });
}
