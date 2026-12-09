// SPDX-License-Identifier: MIT OR Apache-2.0
/** Focused real-browser gate for the table deployment/access-view compiler. */
import {chromium} from 'playwright';

const built = await Bun.build({
  entrypoints: ['src/index.ts'],
  outdir: '/private/tmp/umf-table-deployment-browser-dist',
  naming: 'umf.js',
  target: 'browser',
  format: 'esm',
});
if (!built.success) throw new Error(built.logs.map((item) => item.message).join('\n'));

const fixture = await Bun.file('tests/binding/fixtures/table-lifecycle-note.json').text();
const server = Bun.serve({
  hostname: '127.0.0.1',
  port: 0,
  fetch(request) {
    const path = new URL(request.url).pathname;
    if (path === '/umf.js') {
      return new Response(Bun.file('/private/tmp/umf-table-deployment-browser-dist/umf.js'), {
        headers: {'content-type': 'text/javascript'},
      });
    }
    if (path === '/fixture.json') {
      return new Response(fixture, {headers: {'content-type': 'application/json'}});
    }
    return new Response('<!doctype html><html><body>UMF table deployment browser gate</body></html>', {
      headers: {'content-type': 'text/html'},
    });
  },
});

let browser: Awaited<ReturnType<typeof chromium.launch>> | undefined;
try {
  browser = await chromium.launch({
    headless: true,
    ...(process.env.UMF_CHROMIUM_PATH ? {executablePath: process.env.UMF_CHROMIUM_PATH} : {}),
  });
  const page = await browser.newPage();
  await page.goto(`http://127.0.0.1:${server.port}`);
  const result = await page.evaluate(async () => {
    const umf = await import('/umf.js');
    const source = await (await fetch('/fixture.json')).text();
    const configuration = {
      module: 'demo', schema: 'browser_demo', ownerRole: 'browser_owner',
      personRole: 'browser_person', batchRole: 'browser_batch', groupRoles: {readers: 'browser_readers'},
    };
    const make = () => {
      const document = JSON.parse(source);
      const module = document.modules[0];
      const record = module.elements.find((item: {id: string}) => item.id === 'Note');
      module.elements.push({
        id: 'observed', kind: 'field', scalarType: 'timestamp', cardinality: 'one',
        nullability: 'required', extensions: {},
      });
      record.members.push({module: 'demo', element: 'observed'});
      module.extensions['umf.tables'].tables[0].columns.push({
        field: {module: 'demo', element: 'observed'}, name: 'observed', nativeType: {kind: 'timestamptz'},
      });
      document.vocabularies['umf.access'] = {version: '0.1.0'};
      module.extensions['umf.access'] = {
        views: [{
          record: {module: 'demo', element: 'Note'},
          selectedKey: {module: 'demo', element: 'Note', key: 'primary'},
          fields: record.members.map((field: {element?: string}) => ({
            field, row: {missing: false, null: false}, create: {missing: false, null: false},
            mutable: false, generated: false, ...(field.element === 'observed' ? {temporal: 'instant'} : {}),
          })),
        }],
        columns: [], search: [], searchBindings: [],
      };
      return document;
    };
    const document = make();
    const exact = JSON.stringify(document);
    const compiled = umf.compileTableDeployment({text: exact, format: 'json', configuration});
    if (compiled.status !== 'compiled') throw new Error(JSON.stringify(compiled.diagnostics));
    if (compiled.bundle.source.utf8 !== exact) throw new Error('compiler changed exact authored bytes');
    if (JSON.stringify(umf.verifyTableDeployment(compiled.bundle)) !== JSON.stringify(compiled.bundle)) {
      throw new Error('browser verifier changed issued deployment');
    }
    const refused = (mutate: (value: any) => void) => {
      const candidate = make();
      mutate(candidate);
      return umf.compileTableDeployment({text: JSON.stringify(candidate), format: 'json', configuration}).status === 'blocked';
    };
    const negatives = [
      refused((value) => { value.vocabularies['umf.access'].version = '0.2.0'; }),
      refused((value) => { value.modules[0].extensions['umf.access'].views[0].futureMeaning = {enabled: true}; }),
      refused((value) => { value.modules[0].extensions['umf.access'].search.push({kind: 'future'}); }),
      refused((value) => { value.modules[0].extensions['umf.access'].views[0].fields[0].row.missing = true; }),
      refused((value) => {
        value.modules[0].elements.find((item: {id: string}) => item.id === 'Note').keys.push({
          id: 'owner-key', name: 'owner-key', fields: [{module: 'demo', element: 'owner'}],
        });
        value.modules[0].extensions['umf.access'].views[0].selectedKey.key = 'owner-key';
      }),
      refused((value) => { value.modules[0].extensions['umf.access'].views[0].fields.at(-1).temporal = 'local'; }),
      refused((value) => { delete value.modules[0].extensions['umf.access'].views[0].fields.at(-1).temporal; }),
      refused((value) => { value.modules[0].extensions['umf.tables'].tables[0].columns.at(-1).nativeType = {kind: 'timestamp'}; }),
    ];
    if (negatives.some((value) => !value)) throw new Error('browser accepted an unsupported access-view meaning');
    return {acceptedSourceDigest: compiled.bundle.sourceDigest, rejectedVectors: negatives.length};
  });
  console.log(JSON.stringify({browser: browser.version(), result}, null, 2));
} finally {
  await browser?.close();
  server.stop(true);
}
