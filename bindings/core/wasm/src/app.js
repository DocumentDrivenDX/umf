export const APP_OPERATIONS = Object.freeze(['evaluate', 'validate', 'derive', 'preview', 'lower', 'bind', 'interpret', 'samples', 'checks']);

export function createAppOperations(run) {
  if (typeof run !== 'function') throw new TypeError('An app request runner is required');
  const operations = {};
  for (const operation of APP_OPERATIONS) {
    operations[operation] = request => {
      if (request === null || typeof request !== 'object' || Array.isArray(request)) throw new TypeError('An app request must be an object');
      return run({...request, op: `app/${operation}`});
    };
  }
  return Object.freeze(operations);
}
