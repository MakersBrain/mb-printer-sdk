// SPDX-License-Identifier: AGPL-3.0-or-later
const fs = require("node:fs");
const path = require("node:path");
const {isDeepStrictEqual} = require("node:util");
const wasm = require(process.argv[2]);
// The printer module (story E2-22): its 12 exports, the execution contract,
// the recorded pages of fixtures/protocol/page-plans.json and the pages it
// prepares, the status replies of tests/fixtures/status-frames.json and the
// error codes of fixtures/printer-errors.json.
const expectedExports = [
  "buildInfo", "decodeIpp", "encodeIpp", "executePlan", "matchMedia", "mediaPresets", "parseStatus", "plan",
  "prepare", "printerCapabilities", "protocolPlan", "statusPlan",
];
const exported = Object.keys(wasm).filter(name => typeof wasm[name] === "function").sort();
if (JSON.stringify(exported) !== JSON.stringify(expectedExports)) throw new Error(`exports diverged: ${exported.join(", ")}`);
const planText = text => ({length: Buffer.byteLength(text), sha256: require("node:crypto").createHash("sha256").update(text).digest("hex")});
// Story E2-37: plan and statusPlan return the plan with each write's bytes as
// a Uint8Array; written with each as an array of numbers, it is the plan JSON
// they returned before.
const planJson = plan => JSON.stringify(plan, (_key, value) => value instanceof Uint8Array ? Array.from(value) : value);
// Every export rejects with the wire error of section 8.2. The error codes
// fixture names the error that each text the exports threw before story
// E2-37 now is, so the records, which hold those texts, stay the reference.
const printerErrors = JSON.parse(fs.readFileSync(path.join(__dirname, "../../fixtures/printer-errors.json"), "utf8"));
const errorOf = new Map(printerErrors.cases.map(test => [test.text, test.error]));
const wireFor = text => {
  if (!errorOf.has(text)) throw new Error(`no case of printer-errors.json has the text ${JSON.stringify(text)}`);
  return errorOf.get(text);
};
const isPlainObject = value => value !== null && typeof value === "object" && Object.getPrototypeOf(value) === Object.prototype;
const sameError = (actual, text) => isPlainObject(actual) && isDeepStrictEqual(actual, wireFor(text));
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
const pagePlanFile = JSON.parse(fs.readFileSync(path.join(__dirname, "../../fixtures/protocol/page-plans.json"), "utf8"));
const pagePlans = pagePlanFile.cases;
const recordedPage = page => ({kind: "mono", width: page.raster.width, height: page.raster.height, dpi: page.dpi, pixels: new Uint8Array(Buffer.from(page.raster.packedMsbBase64, "base64")), media: page.media});
for (const test of pagePlans) {
  const pages = test.pages.map(recordedPage);
  const options = test.call === "batch" ? JSON.stringify({...JSON.parse(test.options), batch: true}) : test.options;
  let actual;
  try {
    const plan = wasm.plan(test.model, pages, options);
    if (!plan.actions.every(action => !("bytes" in action) || action.bytes instanceof Uint8Array)) throw new Error(`plan writes that are not bytes: ${test.name}`);
    actual = planText(planJson(plan));
  } catch (error) { actual = {error}; }
  if (test.plan.error !== undefined ? !sameError(actual.error, test.plan.error) : actual.length !== test.plan.length || actual.sha256 !== test.plan.sha256) throw new Error(`WASM page-plans.json case diverged: ${test.name}: ${JSON.stringify(actual)}`);
}
// plan reads each page from JavaScript and refuses what is not a packed mono page.
const goodPage = recordedPage(pagePlans.find(test => test.model === "m03" && test.call === "single").pages[0]);
const planError = (pages, options = "{}") => { try { wasm.plan("m03", pages, options); } catch (error) { return error; } throw new Error("plan accepted an invalid page"); };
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
  if (!sameError(planError(pages), expected)) throw new Error(`plan page check diverged: ${JSON.stringify(planError(pages))}`);
}
if (!sameError(planError(Array(1500).fill(goodPage), '{"batch":true}'), "batch document count exceeds processing limit")) throw new Error("plan batch count diverged");
// Past the batch count, the pages are not read: the count error comes even
// when they are too large together, after the options' errors.
const largePage = {...goodPage, width: 8000, height: 1000, pixels: new Uint8Array(1000 * 1000)};
if (!sameError(planError(Array(1001).fill(largePage), '{"batch":true}'), "batch document count exceeds processing limit")) throw new Error("plan batch count of large pages diverged");
if (!isDeepStrictEqual(planError(Array(1001).fill(largePage), '{"retry":true}'), planError([goodPage], '{"retry":true}')) || planError([goodPage], '{"retry":true}').code !== "request.invalid_json") throw new Error("plan options error before the count diverged");
if (!sameError(planError(Array(60).fill(largePage), '{"batch":true}'), "pages exceed processing limit")) throw new Error("plan total pixel limit diverged");
// Whatever JavaScript passes, plan and parseStatus refuse it with a wire
// error and never throw through WebAssembly: values that are not arrays, and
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
  if (!sameError(planError(pages), expected)) throw new Error(`plan robustness diverged: ${JSON.stringify(planError(pages))} != ${expected}`);
}
const statusError = frames => { try { wasm.parseStatus("m110", frames); } catch (error) { return error; } throw new Error("parseStatus accepted invalid frames"); };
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
  if (!sameError(statusError(frames), expected)) throw new Error(`parseStatus robustness diverged: ${JSON.stringify(statusError(frames))} != ${expected}`);
}
// Refusals leave nothing behind in the module: many of them, then a valid
// call still plans.
for (let index = 0; index < 20000; index += 1) {
  planError(null);
  statusError(null);
  planError(throwingIndex(goodPage));
}
if (wasm.plan("m03", [goodPage], "{}").protocol !== "m-series") throw new Error("plan of one page failed");
// plan reads the job options in the WebAssembly build too: two copies, each
// with its own init, at the density asked for.
const optionPlan = wasm.plan("m03", [goodPage], JSON.stringify({copies: 2, density: 8}));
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
  try { actual = {status: wasm.parseStatus(test.model, frames)}; } catch (error) { actual = {error}; }
  const same = test.expected.error !== undefined ? sameError(actual.error, test.expected.error) : actual.status === test.expected.status;
  if (!same) throw new Error(`parseStatus diverged: ${test.name}: ${JSON.stringify(actual)} != ${JSON.stringify(test.expected)}`);
  if (actual.status?.includes('"media":{')) namedMedia += 1;
}
if (namedMedia < 2) throw new Error(`parseStatus named the media of only ${namedMedia} replies`);
// Story E4-20: prepare makes each page of the file's prepared list the
// recorded packed page, one page or two in a call, as a MonoPage of the
// page's dpi and media; the grey page of a v5 document prepares to that
// document's page and plans as its case does; a mono page comes back as it
// is.
const preparedPage = page => ({kind: page.kind, width: page.width, height: page.height, dpi: page.dpi, pixels: new Uint8Array(Buffer.from(page.pixelsBase64, "base64")), media: page.media, ...(page.regions === undefined ? {} : {regions: page.regions})});
const base64 = bytes => Buffer.from(bytes).toString("base64");
for (const test of pagePlanFile.prepared) {
  const page = preparedPage(test.page);
  const prepared = wasm.prepare([page, page], test.raster);
  if (!Array.isArray(prepared) || prepared.length !== 2) throw new Error(`prepare returned other than two pages: ${test.name}`);
  for (const mono of prepared) {
    if (JSON.stringify(Object.keys(mono)) !== '["kind","width","height","dpi","pixels","media"]' || mono.kind !== "mono" || !(mono.pixels instanceof Uint8Array)) throw new Error(`prepare returned other than a MonoPage: ${test.name}`);
    if (mono.width !== test.prepared.width || mono.height !== test.prepared.height || mono.dpi !== test.page.dpi || !isDeepStrictEqual(mono.media, test.page.media) || base64(mono.pixels) !== test.prepared.packedMsbBase64) throw new Error(`WASM prepared page diverged: ${test.name}`);
  }
  if (test.document === undefined) continue;
  const planned = pagePlans.filter(item => item.call === "single" && item.pages[0].document === test.document);
  if (planned.length === 0) throw new Error(`no case plans ${test.document}`);
  for (const item of planned) {
    const actual = planText(planJson(wasm.plan(item.model, prepared.slice(0, 1), item.options)));
    if (actual.length !== item.plan.length || actual.sha256 !== item.plan.sha256) throw new Error(`prepared page planned otherwise: ${test.name}: ${item.name}`);
  }
}
{
  const [mono] = wasm.prepare([goodPage], {});
  if (base64(mono.pixels) !== base64(goodPage.pixels) || mono.width !== goodPage.width || !isDeepStrictEqual(mono.media, goodPage.media)) throw new Error("prepare changed a mono page");
  // A mono page's regions are not read.
  if (base64(wasm.prepare([{...goodPage, regions: "e2-37-marker"}], {})[0].pixels) !== base64(goodPage.pixels)) throw new Error("prepare read a mono page's regions");
}
// The caps of a call, taken at the cap: 1,000 pages, 10,000 regions, and
// regions over twice the dots of the one page of a call. One more of each is
// a case of fixtures/printer-errors.json.
{
  const media = {widthUm: 10000, heightUm: 10000, continuous: false};
  const greyPage = (width, height, regions) => ({kind: "grey", width, height, dpi: 203, pixels: new Uint8Array(width * height).fill(128), media, ...(regions === undefined ? {} : {regions})});
  if (wasm.prepare(Array(1000).fill(greyPage(1, 1)), {}).length !== 1000) throw new Error("prepare refused 1,000 pages");
  if (wasm.prepare([greyPage(100, 100, Array(10000).fill({x: 0, y: 0, width: 1, height: 1, dither: "atkinson"}))], {}).length !== 1) throw new Error("prepare refused 10,000 regions");
  const whole = {x: 0, y: 0, width: 10, height: 10, dither: "floyd-steinberg"};
  const [twice] = wasm.prepare([greyPage(10, 10, [whole, {...whole, dither: "bayer"}])], {});
  const [bayer] = wasm.prepare([greyPage(10, 10)], {dither: "bayer"});
  if (base64(twice.pixels) !== base64(bayer.pixels)) throw new Error("the last of two whole-page regions did not win");
  // Raster settings and regions are read member by member: a member left
  // undefined is left out, and a getter that throws is refused, the
  // regions' own getter included.
  if (base64(wasm.prepare([greyPage(10, 10, [{...whole, dither: undefined, threshold: undefined}])], {dither: "bayer", threshold: undefined})[0].pixels) !== base64(bayer.pixels)) throw new Error("prepare read an undefined member");
  const refusal = (pages, raster = {}) => { try { wasm.prepare(pages, raster); } catch (error) { return error; } throw new Error("prepare accepted a throwing getter"); };
  const throws = object => Object.defineProperty(object, "dither", {enumerable: true, get() { throw new Error("e2-37-marker"); }});
  for (const [error, code, details] of [
    [refusal([Object.defineProperty(greyPage(2, 1), "regions", {get() { throw new Error("e2-37-marker"); }})]), "prepare.invalid_page", {page: 0, field: "/regions"}],
    [refusal([greyPage(2, 1), greyPage(2, 1, [whole, throws({x: 0, y: 0, width: 1, height: 1})])]), "prepare.invalid_page", {item: 1, page: 1, field: "/regions"}],
    [refusal([greyPage(2, 1)], throws({})), "request.invalid_argument", undefined],
  ]) {
    if (!isPlainObject(error) || error.code !== code || !isDeepStrictEqual(error.details, details) || JSON.stringify(error).includes("e2-37-marker")) throw new Error(`prepare refused a throwing getter otherwise: ${JSON.stringify(error)}`);
  }
}
// statusPlan returns its plan with the writes as bytes too: its actions,
// then its protocol, and executePlan takes it written as plan JSON.
const statusPlan = wasm.statusPlan("m110");
if (JSON.stringify(Object.keys(statusPlan)) !== '["actions","protocol"]' || statusPlan.protocol !== "m110") throw new Error("statusPlan keys diverged");
const statusWrites = statusPlan.actions.filter(action => action.action === "command-write");
if (statusWrites.length === 0 || !statusWrites.every(action => action.bytes instanceof Uint8Array && action.bytes[0] === 0x1f && action.bytes[1] === 0x11)) throw new Error("statusPlan writes diverged");
if (!planJson(statusPlan).includes('"bytes":[31,17,')) throw new Error("statusPlan JSON diverged");
// Story E2-37: every case of fixtures/printer-errors.json rejects with its
// wire error, a plain object of the fixture's codes, and no error holds the
// marker string the requests put where request data could reach a message.
const decode = value => {
  if (Array.isArray(value)) return value.map(decode);
  if (value === null || typeof value !== "object") return value;
  if ("$bytes" in value) return Uint8Array.from(Buffer.from(value.$bytes, "hex"));
  if ("$zeros" in value) return new Uint8Array(value.$zeros);
  if ("$string" in value) return value.$string.repeat(value.$times);
  if ("$repeat" in value) return Array(value.$times).fill(decode(value.$repeat));
  if ("$transport" in value) {
    const transport = {writes: [], async subscribeNotifications() { return false; }, async write(bytes) { this.writes.push(Array.from(bytes)); }, async waitForResponse() { return {kind: "timeout"}; }};
    const limit = value.$transport.payloadLimit;
    return Object.defineProperty(transport, "payloadLimit", {get() { if (limit === "$throws") throw new Error("e2-37-marker"); return limit; }});
  }
  return Object.fromEntries(Object.entries(value).map(([key, item]) => [key, decode(item)]));
};
(async () => {
  const messages = new Map(printerErrors.codes.map(({code, message}) => [code, message]));
  const seen = new Set();
  for (const test of printerErrors.cases) {
    let error;
    try { await wasm[test.export](...decode(test.args)); } catch (thrown) { error = thrown; }
    if (error === undefined) throw new Error(`printer-errors.json case resolved: ${test.name}`);
    if (!isPlainObject(error) || !isDeepStrictEqual(error, test.error)) throw new Error(`printer-errors.json case diverged: ${test.name}: ${JSON.stringify(error)}`);
    if (messages.get(error.code) !== error.message || JSON.stringify(error).includes("e2-37-marker")) throw new Error(`printer-errors.json message diverged: ${test.name}`);
    seen.add(error.code);
  }
  if (seen.size !== messages.size) throw new Error(`printer-errors.json codes without a case: ${[...messages.keys()].filter(code => !seen.has(code)).join(", ")}`);
  // Each accepted request resolves alike from both its argument lists and
  // writes the same bytes: a plan object executes as its plan JSON.
  for (const test of printerErrors.accepted) {
    const [args, sameAs] = [decode(test.args), decode(test.sameAs)];
    const [result, expected] = [await wasm[test.export](...args), await wasm[test.export](...sameAs)];
    if (result.status !== "completed" || !isDeepStrictEqual(result, expected) || args[1].writes.length === 0 || !isDeepStrictEqual(args[1].writes, sameAs[1].writes)) throw new Error(`printer-errors.json accepted request diverged: ${test.name}`);
  }
  // Story E2-45b: executePlan reads a plan object without JSON text. Every
  // plan of fixtures/protocol/page-plans.json (the E2-02 page plans) and the
  // reference plan of each model of the execution contract execute the same
  // writes as an object, as its plan JSON and as that JSON parsed, whose
  // writes are arrays of numbers, and the writes are the plan's bytes.
  const recording = () => ({payloadLimit: 512, writes: [], async subscribeNotifications() { return false; }, async write(bytes, _signal, kind) { this.writes.push([kind, Buffer.from(bytes).toString("hex")]); }, async waitForResponse() { return {kind: "timeout"}; }});
  const fast = {unsafeDiagnosticReductionMs: 1e9};
  const execute = async plan => { const transport = recording(); return {result: await wasm.executePlan(plan, transport, fast), writes: transport.writes}; };
  const hex = bytes => Buffer.from(bytes).toString("hex");
  const sameWrites = async (name, plan) => {
    const [object, text, parsed] = [await execute(plan), await execute(planJson(plan)), await execute(JSON.parse(planJson(plan)))];
    const planned = plan.actions.filter(action => "bytes" in action).map(action => hex(action.bytes)).join("");
    if (object.result.status !== "completed" || object.writes.length === 0 || !isDeepStrictEqual(object, text) || !isDeepStrictEqual(object, parsed) || object.writes.map(([, bytes]) => bytes).join("") !== planned) throw new Error(`plan object executed other writes: ${name}: ${JSON.stringify(object.result)}`);
    return object;
  };
  let executedPagePlans = 0;
  for (const test of pagePlans) {
    if (test.plan.error !== undefined) continue;
    const options = test.call === "batch" ? JSON.stringify({...JSON.parse(test.options), batch: true}) : test.options;
    await sameWrites(test.name, wasm.plan(test.model, test.pages.map(recordedPage), options));
    executedPagePlans += 1;
  }
  if (executedPagePlans !== 11) throw new Error(`page plans executed as objects: ${executedPagePlans}`);
  for (const model of execution.models) {
    const plan = JSON.parse(wasm.protocolPlan(model, execution.raster.widthBytes, execution.raster.height, JSON.stringify(matrixBytes)));
    for (const action of plan.actions) if ("bytes" in action) action.bytes = Uint8Array.from(action.bytes);
    await sameWrites(`protocolPlan ${model}`, plan);
  }
  // Each write's bytes are read whatever kind of Uint8Array holds them: a
  // view into a larger buffer, a Node Buffer from its pool, a subclass's
  // instance, an empty or a shared buffer's view. A proxy, a getter or a
  // member that throws, a revoked proxy and a BigInt are refused with
  // execute.invalid_plan, and nothing throws through WebAssembly.
  const objectPlan = actions => ({protocol: "m-series", source_commit: "e2-45b", actions});
  const write = (bytes, extra = {}) => ({action: "command-write", name: "e2-45b", bytes, atomic: true, ...extra});
  const rasterWrite = bytes => ({action: "raster-write", bytes, logical_chunk: 4, delay_after_each_physical_write_ms: 0});
  class OwnBytes extends Uint8Array {}
  const backing = Uint8Array.of(9, 9, 1, 2, 3, 4, 5, 6, 9);
  const shared = new Uint8Array(new SharedArrayBuffer(6)); shared.set([1, 2, 3, 4, 5, 6]);
  const reference = await execute(planJson(objectPlan([write([1, 2, 3]), rasterWrite([1, 2, 3, 4, 5, 6])])));
  for (const [name, first, raster] of [
    ["a view into a larger buffer", backing.subarray(2, 5), backing.subarray(2, 8)],
    ["a Buffer", Buffer.from([1, 2, 3]), Buffer.from([1, 2, 3, 4, 5, 6])],
    ["a subclass", OwnBytes.of(1, 2, 3), OwnBytes.of(1, 2, 3, 4, 5, 6)],
    ["a shared buffer's view", shared.subarray(0, 3), shared],
  ]) {
    const actual = await execute(objectPlan([write(first), rasterWrite(raster)]));
    if (actual.result.status !== "completed" || !isDeepStrictEqual(actual, reference)) throw new Error(`plan object bytes diverged: ${name}: ${JSON.stringify(actual)}`);
  }
  const empty = await execute(objectPlan([write(new Uint8Array(0)), write(Uint8Array.of(1))]));
  if (!isDeepStrictEqual(empty, await execute(planJson(objectPlan([write([]), write([1])]))))) throw new Error("plan object of empty bytes diverged");
  const invalidPlan = printerErrors.cases.find(test => test.name === "a plan that is a number").error;
  const revokedAction = Proxy.revocable({}, {}); revokedAction.revoke();
  const revokedPlan = Proxy.revocable({}, {}); revokedPlan.revoke();
  for (const [name, plan] of [
    ["a revoked plan", revokedPlan.proxy],
    ["an array", [write(Uint8Array.of(1))]],
    ["actions whose getter throws", {protocol: "m-series", get actions() { return throwing(); }}],
    ["actions whose length throws", objectPlan(throwingLength(write(Uint8Array.of(1))))],
    ["an action whose index throws", objectPlan(throwingIndex(write(Uint8Array.of(1))))],
    ["a revoked action", objectPlan([revokedAction.proxy])],
    ["bytes whose getter throws", objectPlan([{action: "command-write", name: "e2-45b", atomic: true, get bytes() { return throwing(); }}])],
    ["bytes whose length throws", objectPlan([write(new LyingBytes(3))])],
    ["bytes behind a proxy", objectPlan([write(new Proxy(Uint8Array.of(1), {}))])],
    ["bytes behind a proxy whose prototype throws", objectPlan([write(new Proxy(Uint8Array.of(1), {getPrototypeOf: throwing}))])],
    ["bytes of another typed array", objectPlan([write(Uint16Array.of(1))])],
    ["a BigInt", objectPlan([write(Uint8Array.of(1), {name: 1n})])],
    ["a protocol whose getter throws", {source_commit: "e2-45b", actions: [], get protocol() { return throwing(); }}],
    ["no protocol", {source_commit: "e2-45b", actions: []}],
    ["no actions", {protocol: "m-series", source_commit: "e2-45b"}],
    ["a write without its bytes", objectPlan([{action: "command-write", name: "e2-45b", atomic: true}])],
    ["a delay of a fraction", objectPlan([{action: "delay", milliseconds: 0.5}])],
  ]) {
    let error;
    try { await wasm.executePlan(plan, recording(), {}); } catch (thrown) { error = thrown; }
    if (!isPlainObject(error) || !isDeepStrictEqual(error, invalidPlan)) throw new Error(`plan object refusal diverged: ${name}: ${JSON.stringify(error)}`);
  }
  // Refused too: a write whose buffer was transferred (detached) or shrunk
  // under its view, which must never be written as no bytes; bytes behind a
  // proxy, however well it answers; a subclass whose length lies; a lone
  // surrogate, which serde refuses in plan JSON; and actions whose length is
  // that of a huge sparse array, which the module must not allocate for. A
  // good plan still executes after them.
  const transferred = bytes => { structuredClone(bytes.buffer, {transfer: [bytes.buffer]}); return bytes; };
  const shrunk = () => { const buffer = new ArrayBuffer(8, {maxByteLength: 16}); const view = new Uint8Array(buffer, 4, 4); view.set([1, 2, 3, 4]); buffer.resize(2); return view; };
  class LongBytes extends Uint8Array { get length() { return 2; } }
  const answering = new Proxy(Uint8Array.of(1, 2, 3), {get(target, key) { const value = Reflect.get(target, key); return typeof value === "function" ? value.bind(target) : value; }});
  const sparse = length => { const actions = []; actions.length = length; return actions; };
  for (const [name, plan] of [
    ["a command write of a transferred buffer", objectPlan([write(transferred(Uint8Array.of(1, 2, 3)))])],
    ["a raster write of a transferred buffer", objectPlan([rasterWrite(transferred(Uint8Array.of(1, 2, 3, 4)))])],
    ["a write of a view its resizable buffer shrank under", objectPlan([write(shrunk())])],
    ["bytes behind a proxy that answers", objectPlan([write(answering)])],
    ["a subclass whose length lies", objectPlan([write(LongBytes.of(1, 2, 3))])],
    ["a lone surrogate in a write's name", objectPlan([write(Uint8Array.of(1), {name: "\ud800"})])],
    ["a lone surrogate in the source commit", {protocol: "m-series", source_commit: "\udc00", actions: [write(Uint8Array.of(1))]}],
    ["actions of 2**32 - 1 holes", objectPlan(sparse(2 ** 32 - 1))],
    ["actions of 200,000,000 holes", objectPlan(sparse(200_000_000))],
  ]) {
    let error;
    try { await wasm.executePlan(plan, recording(), {}); } catch (thrown) { error = thrown; }
    if (!isPlainObject(error) || !isDeepStrictEqual(error, invalidPlan)) throw new Error(`plan object refusal diverged: ${name}: ${JSON.stringify(error)}`);
  }
  const afterRefusals = await execute(objectPlan([write(Uint8Array.of(1, 2, 3)), rasterWrite(Uint8Array.of(1, 2, 3, 4, 5, 6))]));
  if (!isDeepStrictEqual(afterRefusals, reference)) throw new Error("a plan object after the refusals diverged");
  // A subclass's own buffer and byteOffset getters never run: the module
  // reads the view through the intrinsic getters, and writes its real bytes.
  let overridesRan = 0;
  class CountedBytes extends Uint8Array {
    get buffer() { overridesRan += 1; return new ArrayBuffer(8); }
    get byteOffset() { overridesRan += 1; return 1; }
  }
  const counted = await execute(objectPlan([write(CountedBytes.of(1, 2, 3)), rasterWrite(CountedBytes.of(1, 2, 3, 4, 5, 6))]));
  if (overridesRan !== 0 || !isDeepStrictEqual(counted, reference)) throw new Error(`plan object read a subclass's own getters: ${overridesRan}`);
  // A number is read as serde reads the text JSON.stringify writes for it:
  // the object and its plan JSON resolve or reject alike, whatever the
  // number, in a u64 member (a wait's timeout) and in a usize member (a
  // raster's logical chunk), and the waits get the same timeouts.
  const outcome = async plan => {
    const transport = {...recording(), timeouts: [], async waitForResponse(timeoutMs) { this.timeouts.push(timeoutMs); return {kind: "timeout"}; }};
    try { return {result: await wasm.executePlan(plan, transport, fast), writes: transport.writes, timeouts: transport.timeouts}; } catch (error) { return {error}; }
  };
  for (const number of [-0, 0, NaN, Infinity, -Infinity, -1, 0.5, 2 ** 32, 2 ** 53 - 1, 2 ** 53, 2 ** 53 + 2, 2 ** 60, 2 ** 64, 1e20, 1e21, Number.MAX_VALUE, 5e-324]) {
    for (const [member, plan] of [
      ["timeout_ms", objectPlan([{action: "wait-for-response", timeout_ms: number, fallback_delay_ms: 0, validation: "any-notification"}, write(Uint8Array.of(1))])],
      ["logical_chunk", objectPlan([{action: "raster-write", bytes: Uint8Array.of(1, 2), logical_chunk: number, delay_after_each_physical_write_ms: 0}])],
    ]) {
      const [object, text] = [await outcome(plan), await outcome(planJson(plan))];
      if (!isDeepStrictEqual(object, text)) throw new Error(`plan object number diverged from its JSON: ${member} ${number}: ${JSON.stringify(object)} != ${JSON.stringify(text)}`);
    }
  }
  // Every action, collect-response included, executes as its plan JSON.
  const everyAction = objectPlan([
    {action: "job-boundary", kind: "start"}, {action: "subscribe-notifications"}, write(Uint8Array.of(1)),
    {action: "raster-write", bytes: Uint8Array.of(1, 2, 3), logical_chunk: 2, delay_after_each_physical_write_ms: 0},
    {action: "delay", milliseconds: 0}, {action: "wait-for-response", timeout_ms: 1, fallback_delay_ms: 0, validation: "any-notification"},
    {action: "collect-response", timeout_ms: 1, idle_timeout_ms: 1, maximum_bytes: 4, validation: "brother-wifi-scan"},
    {action: "job-boundary", kind: "end"},
  ]);
  const [everyObject, everyText] = [await outcome(everyAction), await outcome(planJson(everyAction))];
  if (!everyObject.result || !isDeepStrictEqual(everyObject, everyText)) throw new Error(`plan object of every action diverged: ${JSON.stringify(everyObject)}`);
  // The status plans the module returns execute as they are.
  for (const model of ["m110", "ql-1100"]) {
    const result = await wasm.executePlan(wasm.statusPlan(model), decode({$transport: {payloadLimit: 512}}), {});
    if (result.status !== "completed") throw new Error(`statusPlan object of ${model} not executed: ${JSON.stringify(result)}`);
  }
  console.log("Node/WASM shared fixture equivalence passed (printer module)");
})().catch(error => { console.error(error); process.exitCode = 1; });
