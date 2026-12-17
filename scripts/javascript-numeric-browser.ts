// SPDX-License-Identifier: MIT OR Apache-2.0
import {chromium} from 'playwright';
import {CURRENT_CORE_VERSION} from '../src/model/types';
// @covers US-054-AC7
// @covers US-054-AC9
const browserAssets: Record<string, string> = {
 '/umf-browser.js': 'text/javascript',
 '/umf_core_wasm.js': 'text/javascript',
 '/umf_core_wasm_bg.wasm': 'application/wasm',
};
const server=Bun.serve({port:0,hostname:'127.0.0.1',fetch(request){
 const path=new URL(request.url).pathname;
 if(path==='/')return new Response('<!doctype html><title>UMF numeric verification</title>',{headers:{'content-type':'text/html'}});
 const contentType=browserAssets[path];
 return contentType?new Response(Bun.file(`dist${path}`),{headers:{'content-type':contentType}}):new Response(null,{status:404});
}});
const browser=await chromium.launch({headless:true,...(process.env.UMF_CHROMIUM_PATH?{executablePath:process.env.UMF_CHROMIUM_PATH}:{})});
try {
 const page=await browser.newPage();await page.goto(`http://127.0.0.1:${server.port}`);
 const result=await page.evaluate(async(coreVersion:string)=>{
  const path='/umf-browser.js',u=await import(path);let checks=0;
  const check=(v:boolean)=>{checks++;if(!v)throw new Error('Numeric browser check '+checks);};
  const refuses=(fn:()=>unknown)=>{let refused=false;try{fn();}catch{refused=true;}check(refused);};
  for(const value of [0,-0,1,-1,Number.MAX_SAFE_INTEGER,2**53])check(Object.is(u.numericToNumberLossless(u.admitJavascriptNumber(value,'integer')),value));
  for(const value of [0.1,0.3,Number.MIN_VALUE,Number.MAX_VALUE,Infinity,NaN])refuses(()=>u.admitJavascriptNumber(value,'decimal'));
  check(Object.is(u.numericToNumberLossless(u.admitJavascriptNumber(-0,'decimal')),-0));
  check(u.numericToNumberLossless(u.exactDecimal('0.1000000000000000055511151231257827021181583404541015625'))===0.1);
  check(u.numericToNumberLossless(u.exactDecimal(5n**1074n+'e-1074'))===Number.MIN_VALUE);
  check(u.integerToBigInt(u.integerFromBigInt(9223372036854775807n))===9223372036854775807n);
  refuses(()=>u.numericToNumberLossless(u.exactDecimal('0.1')));
  refuses(()=>u.numericToNumberLossless(u.integerFromBigInt(9007199254740993n)));
  const large=1e30;
  const numericJson=u.writeJsonValue({large,negativeZero:-0},'json');
  check(numericJson.includes(BigInt(large).toString()));
  const decoded=u.readJsonValue(numericJson,'json');
  check(decoded.large===large);
  check(Object.is(decoded.negativeZero,-0));
  refuses(()=>u.readJsonValue('9007199254740993','json'));
  for(const value of [NaN,Infinity,-Infinity])refuses(()=>u.writeJsonValue(value,'json'));
  const document={umf:coreVersion,id:'numeric-browser',vocabularies:{},future:{preserved:'yes'},modules:[{id:'m',namespace:'',elements:[{id:'n',kind:'field',scalarType:'integer',examples:[] as {integerToken:string}[],facets:{integerWidth:{bits:64,signed:true}},extensions:{}}]}]};
  const context={document,field:{module:'m',element:'n'}};
  document.modules[0]!.elements[0]!.examples=[u.integerFromBigInt(9223372036854775807n,context)];
  refuses(()=>u.integerFromBigInt(9223372036854775808n,context));
  for(const format of ['json','yaml']){const copy=u.readDocument(u.writeDocument(document,format),format);check(u.integerToBigInt(copy.modules[0].elements[0].examples[0],{...context,document:copy})===9223372036854775807n);check(copy.future.preserved==='yes');}
  const decimalDocument={umf:coreVersion,id:'decimal-browser',vocabularies:{},modules:[{id:'m',namespace:'',elements:[{id:'n',kind:'field',scalarType:'decimal',facets:{precision:4,scale:2,range:{max:{decimalToken:'10'},maxInclusive:false}},extensions:{}}]}]};
  const decimalContext={document:decimalDocument,field:{module:'m',element:'n'}};
  check(u.exactDecimal('1.2500',decimalContext).decimalToken==='1.2500');
  check(u.numericToNumberLossless(u.admitJavascriptNumber(0.5,'decimal',decimalContext),decimalContext)===0.5);
  refuses(()=>u.exactDecimal('10',decimalContext));refuses(()=>u.exactDecimal('1.251',decimalContext));
  check(typeof (globalThis as any).Bun==='undefined' && typeof (globalThis as any).process==='undefined');
  return {checks};
 },CURRENT_CORE_VERSION);
 console.log(JSON.stringify({browser:browser.version(),...result}));
}finally {await browser.close();server.stop(true);}
