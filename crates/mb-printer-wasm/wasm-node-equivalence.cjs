// SPDX-License-Identifier: AGPL-3.0-or-later
const fs = require("node:fs");
const path = require("node:path");
const wasm = require(process.argv[2]);
// The printer module (story E2-22): its 11 exports, the execution contract,
// the recorded pages of fixtures/protocol/page-plans.json and the status
// replies of tests/fixtures/status-frames.json.
const expectedExports = [
  "buildInfo", "decodeIpp", "encodeIpp", "executePlan", "matchMedia", "mediaPresets", "parseStatus", "plan",
  "printerCapabilities", "protocolPlan", "statusPlan",
];
const exported = Object.keys(wasm).filter(name => typeof wasm[name] === "function").sort();
if (JSON.stringify(exported) !== JSON.stringify(expectedExports)) throw new Error(`exports diverged: ${exported.join(", ")}`);
const planText = text => ({length: Buffer.byteLength(text), sha256: require("node:crypto").createHash("sha256").update(text).digest("hex")});
const execution = JSON.parse(fs.readFileSync(path.join(__dirname,"../mb-printer-native/tests/fixtures/execution-contract.json"),"utf8"));
const matrixBytes = Array.from({length:execution.raster.widthBytes*execution.raster.height},(_,index)=>index&255);
const debugValidation = value => value === "brother-status32" ? "BrotherStatus32" : "AnyNotification";
for (const model of execution.models) {
  const actions = JSON.parse(wasm.protocolPlan(model,execution.raster.widthBytes,execution.raster.height,JSON.stringify(matrixBytes))).actions;
  for (const payload of execution.payloads) {
    const events=[];
    for (const action of actions) {
      if(action.action==="job-boundary")events.push(`b:${action.kind==="start"?"Start":"End"}`);
      else if(action.action==="subscribe-notifications")events.push("s");
      else if(action.action==="delay")events.push(`d:${action.milliseconds}`);
      else if(action.action==="command-write")events.push(`w:${Buffer.from(action.bytes).toString("hex")}`);
      else if(action.action==="raster-write")for(let logical=0;logical<action.bytes.length;logical+=action.logical_chunk)for(let physical=logical;physical<Math.min(logical+action.logical_chunk,action.bytes.length);physical+=payload){events.push(`w:${Buffer.from(action.bytes.slice(physical,Math.min(physical+payload,logical+action.logical_chunk,action.bytes.length))).toString("hex")}`);events.push(`d:${action.delay_after_each_physical_write_ms}`)}
      else if(action.action==="wait-for-response")events.push(`q:${action.timeout_ms}:${action.fallback_delay_ms}:${debugValidation(action.validation)}`);
    }
    const digest=require("node:crypto").createHash("sha256").update(JSON.stringify(events)).digest("hex");
    if(digest!==execution.expectedSha256[`${model}@${payload}`])throw new Error(`native/WASM physical matrix diverged: ${model}@${payload}`);
  }
}
// The printer side alone: the recorded pages of fixtures/protocol/page-plans.json
// plan to the recorded plan.
const pagePlans = JSON.parse(fs.readFileSync(path.join(__dirname, "../../fixtures/protocol/page-plans.json"), "utf8")).cases;
const recordedPage = page => ({kind: "mono", width: page.raster.width, height: page.raster.height, dpi: page.dpi, pixels: new Uint8Array(Buffer.from(page.raster.packedMsbBase64, "base64")), media: page.media});
for (const test of pagePlans) {
  const pages = test.pages.map(recordedPage);
  const options = test.call === "batch" ? JSON.stringify({...JSON.parse(test.options), batch: true}) : test.options;
  let actual;
  try { actual = planText(wasm.plan(test.model, pages, options)); } catch (error) { actual = {error: String(error)}; }
  if (actual.error !== test.plan.error || actual.length !== test.plan.length || actual.sha256 !== test.plan.sha256) throw new Error(`WASM page-plans.json case diverged: ${test.name}: ${JSON.stringify(actual)}`);
}
// plan reads each page from JavaScript and refuses what is not a packed mono page.
const goodPage = recordedPage(pagePlans.find(test => test.model === "m03" && test.call === "single").pages[0]);
const planError = (pages, options = "{}") => { try { wasm.plan("m03", pages, options); } catch (error) { return String(error); } throw new Error("plan accepted an invalid page"); };
for (const [pages, expected] of [
  [[{...goodPage, kind: "grey"}], "page 0: only a mono page can be planned"],
  [[{...goodPage, pixels: [...goodPage.pixels]}], "page 0: pixels must be a Uint8Array"],
  [[{...goodPage, pixels: goodPage.pixels.subarray(1)}], "page 0: pixel buffer has the wrong length"],
  [[{...goodPage, width: 1.5}], "page 0: width must be a whole number of dots"],
  [[{...goodPage, dpi: 0}], "page 0: dpi must be a whole number from 1 to 65535"],
  [[{...goodPage, media: {...goodPage.media, continuous: 1}}], "page 0: media.continuous must be a boolean"],
  [[{...goodPage, media: {...goodPage.media, widthUm: 0}}], "page 0: media.widthUm must be a positive whole number of micrometres"],
  [[{...goodPage, media: {...goodPage.media, heightUm: -5}}], "page 0: media.heightUm must be a positive whole number of micrometres"],
  [[{...goodPage, media: null}], "page 0: media.widthUm must be a positive whole number of micrometres"],
  [[goodPage, null], "page 1: not an object"],
  [[goodPage, goodPage], "a job that is not a batch plans exactly one page"],
  [Array(1500).fill(goodPage), "a job that is not a batch plans exactly one page"],
]) {
  if (planError(pages) !== expected) throw new Error(`plan page check diverged: ${planError(pages)}`);
}
if (planError(Array(1500).fill(goodPage), '{"batch":true}') !== "batch document count exceeds processing limit") throw new Error("plan batch count diverged");
// Past the batch count, the pages are not read: the count error comes even
// when they are too large together, after the options' errors.
const largePage = {...goodPage, width: 8000, height: 1000, pixels: new Uint8Array(1000 * 1000)};
if (planError(Array(1001).fill(largePage), '{"batch":true}') !== "batch document count exceeds processing limit") throw new Error("plan batch count of large pages diverged");
if (planError(Array(1001).fill(largePage), '{"retry":true}') !== planError([goodPage], '{"retry":true}')) throw new Error("plan options error before the count diverged");
if (planError(Array(60).fill(largePage), '{"batch":true}') !== "pages exceed processing limit") throw new Error("plan total pixel limit diverged");
// Whatever JavaScript passes, plan and parseStatus refuse it with a string
// and never throw through WebAssembly: values that are not arrays, and
// getters, proxy traps and subclasses that throw.
const throwing = () => { throw new Error("getter"); };
const throwingIndex = value => { const array = [value]; Object.defineProperty(array, 0, {get: throwing}); return array; };
const throwingLength = value => new Proxy([value], {get(target, key) { if (key === "length") throwing(); return target[key]; }});
class LyingBytes extends Uint8Array { get length() { throwing(); } }
const revoked = Proxy.revocable([], {}); revoked.revoke();
for (const [pages, expected] of [
  [null, "pages must be an array"],
  [undefined, "pages must be an array"],
  [{}, "pages must be an array"],
  [42, "pages must be an array"],
  [revoked.proxy, "pages must be an array"],
  [throwingLength(goodPage), "pages must be an array"],
  [throwingIndex(goodPage), "page 0: not an object"],
  [[{...goodPage, get kind() { return throwing(); }}], "page 0: only a mono page can be planned"],
  [[{...goodPage, pixels: new LyingBytes(goodPage.pixels)}], "page 0: pixels must be a Uint8Array"],
  [[{...goodPage, pixels: new Proxy(goodPage.pixels, {getPrototypeOf: throwing})}], "page 0: pixels must be a Uint8Array"],
  [[{...goodPage, pixels: new Proxy(goodPage.pixels, {get(target, key) { if (key === "length") return target.length; throwing(); }})}], "page 0: pixels must be a Uint8Array"],
]) {
  if (planError(pages) !== expected) throw new Error(`plan robustness diverged: ${planError(pages)} != ${expected}`);
}
const statusError = frames => { try { wasm.parseStatus("m110", frames); } catch (error) { return String(error); } throw new Error("parseStatus accepted invalid frames"); };
const frame = Uint8Array.of(0x1a, 0x05, 0x99);
for (const [frames, expected] of [
  [null, "status frames must be an array"],
  [undefined, "status frames must be an array"],
  [{}, "status frames must be an array"],
  [42, "status frames must be an array"],
  [throwingLength(frame), "status frames must be an array"],
  [throwingIndex(frame), "status frame 0 must be a Uint8Array"],
  [[new LyingBytes(frame)], "status frame 0 must be a Uint8Array"],
  [[[0x1a, 0x05, 0x99]], "status frame 0 must be a Uint8Array"],
  [Array(100001).fill(frame), "status frames exceed processing limit"],
]) {
  if (statusError(frames) !== expected) throw new Error(`parseStatus robustness diverged: ${statusError(frames)} != ${expected}`);
}
// Refusals leave nothing behind in the module: many of them, then a valid
// call still plans.
for (let index = 0; index < 20000; index += 1) {
  planError(null);
  statusError(null);
  planError(throwingIndex(goodPage));
}
if (JSON.parse(wasm.plan("m03", [goodPage], "{}")).protocol !== "m-series") throw new Error("plan of one page failed");
// plan reads the job options in the WebAssembly build too: two copies, each
// with its own init, at the density asked for.
const optionPlan = JSON.parse(wasm.plan("m03", [goodPage], JSON.stringify({copies: 2, density: 8})));
const optionCommands = name => optionPlan.actions.filter(action => action.action === "command-write" && action.name === name);
if (optionCommands("ESC @ init").length !== 2) throw new Error("WASM copies option diverged");
const densities = optionCommands("GS | density").map(action => Array.from(action.bytes).join());
if (densities.length === 0 || densities.some(bytes => bytes !== "29,124,8")) throw new Error(`WASM density option diverged: ${densities.join(" ")}`);
// Story E2-09: parseStatus decodes each reply of tests/fixtures/status-frames.json
// to the text tests/equivalence.rs records in `expected`, natively, after checking
// it against the composition of parse_brother_status_json or
// parse_phomemo_status_json with match_media_json the editor made until E2-18.
const statusFixture = JSON.parse(fs.readFileSync(path.join(__dirname, "tests/fixtures/status-frames.json"), "utf8"));
let namedMedia = 0;
for (const test of statusFixture.cases) {
  const frames = test.frames.map(frame => new Uint8Array(Buffer.from(frame, "hex")));
  let actual;
  try { actual = {status: wasm.parseStatus(test.model, frames)}; } catch (error) { actual = {error: String(error)}; }
  if (JSON.stringify(actual) !== JSON.stringify(test.expected)) throw new Error(`parseStatus diverged: ${test.name}: ${JSON.stringify(actual)} != ${JSON.stringify(test.expected)}`);
  if (actual.status?.includes('"media":{')) namedMedia += 1;
}
if (namedMedia < 2) throw new Error(`parseStatus named the media of only ${namedMedia} replies`);
console.log("Node/WASM shared fixture equivalence passed (printer module)");
