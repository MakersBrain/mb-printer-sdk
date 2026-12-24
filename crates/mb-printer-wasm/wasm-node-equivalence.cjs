// SPDX-License-Identifier: AGPL-3.0-or-later
const fs = require("node:fs");
const path = require("node:path");
const wasm = require(process.argv[2]);
const fixture = JSON.parse(fs.readFileSync(path.join(__dirname, "../../fixtures/wasm/equivalence.json"), "utf8"));
const documentJson = JSON.stringify(fixture.document);
// The full module, or the printers-only one that mb-printer-wasm makes
// without its default feature `studio` (story E2-12): the printer half runs
// on both, the Studio half and the exports that render and plan in one call
// only on the full module.
const studio = typeof wasm.renderMonoPage === "function";
const printerExports = [
  "buildInfo", "decodeIpp", "encodeIpp", "executePlan", "matchMedia", "mediaPresets", "parseBrotherStatus",
  "parsePhomemoStatus", "parseStatus", "plan", "printerCapabilities", "protocolPlan", "statusPlan",
];
const studioExports = [
  "buildSheetPdf", "evaluateTemplate", "evaluateTemplateContext", "extractLaPoste", "extractLaPostePdf",
  "materializeRecord", "materializeZoneBatch", "measureDocument", "normalizePdf", "planSheet", "planZoneBatch",
  "renderBatchPdf", "renderMonoPage", "renderPacked", "renderPdf", "renderPng", "renderProtocolBatchPlanWithOptions",
  "renderProtocolPlan", "renderProtocolPlanWithOptions", "validateDocument",
];
const exported = Object.keys(wasm).filter(name => typeof wasm[name] === "function").sort();
const expectedExports = (studio ? [...printerExports, ...studioExports] : printerExports).sort();
if (JSON.stringify(exported) !== JSON.stringify(expectedExports)) throw new Error(`exports diverged: ${exported.join(", ")}`);
const renderGoldens = JSON.parse(fs.readFileSync(path.join(__dirname, "../../fixtures/wasm/render-goldens.json"), "utf8"));
const planText = text => ({length: Buffer.byteLength(text), sha256: require("node:crypto").createHash("sha256").update(text).digest("hex")});
const planRecords = JSON.parse(fs.readFileSync(path.join(__dirname, "../../fixtures/thermal-plan/records.json"), "utf8")).records;
const planDocuments = new Map();
const planDocument = id => {
  if (!planDocuments.has(id)) {
    const [set, name] = id.split("/");
    const file = {
      v5: () => path.join(__dirname, "../../tools/convert-v5/fixtures/v5", `${name}.thermal-input.json`),
      "thermal-plan": () => path.join(__dirname, "../../fixtures/thermal-plan", `${name}.json`),
      derived: () => path.join(__dirname, "../../fixtures/thermal-plan/derived", `${name}.json`),
    }[set];
    if (set === "golden") planDocuments.set(id, JSON.stringify(renderGoldens.cases.find(test => test.name === name).document));
    else if (file) planDocuments.set(id, fs.readFileSync(file(), "utf8"));
    else throw new Error(`unknown plan record document ${id}`);
  }
  return planDocuments.get(id);
};
if (studio) {
  if (wasm.validateDocument(documentJson) !== "[]") throw new Error("WASM validation diverged");
  for (const name of fs.readdirSync(path.join(__dirname, "../../fixtures/v4/invalid-semantic"))) {
    const invalid = fs.readFileSync(path.join(__dirname, "../../fixtures/v4/invalid-semantic", name), "utf8");
    if (wasm.validateDocument(invalid) === "[]") throw new Error(`WASM accepted semantic fixture ${name}`);
  }
  const packed = Buffer.from(wasm.renderPacked(documentJson)).toString("hex");
  if (packed !== fixture.expectedPackedHex) throw new Error(`WASM raster diverged: ${packed}`);
  for (const test of renderGoldens.cases) {
    const bytes = Buffer.from(wasm.renderPacked(JSON.stringify(test.document)));
    const digest = require("node:crypto").createHash("sha256").update(bytes).digest("hex");
    if (bytes.length !== test.expectedPackedLength || digest !== test.expectedPackedSha256) throw new Error(`WASM broad render golden diverged: ${test.name}`);
  }
  if (wasm.evaluateTemplate("{{name|trim|upper}}", '{"name":" mb "}') !== "MB") throw new Error("WASM template diverged");
  const templateCorpus = JSON.parse(fs.readFileSync(path.join(__dirname, "../../fixtures/template/corpus.json"), "utf8"));
  for (const test of templateCorpus.cases) {
    try {
      const actual = wasm.evaluateTemplateContext(test.template, JSON.stringify(test.fields), test.locale, test.date);
      if (test.error || actual !== test.output) throw new Error(`${test.name}: ${actual}`);
    } catch (error) {
      if (!test.error || !String(error).includes(test.error)) throw error;
    }
  }
  const materializeFixture = JSON.parse(fs.readFileSync(path.join(__dirname, "../mb-studio-render/fixtures/materialize/parity.json"), "utf8"));
  const materializeDocument = JSON.stringify(materializeFixture.document);
  const materialized = JSON.parse(wasm.materializeRecord(
    materializeDocument,
    JSON.stringify(materializeFixture.records[0]),
    JSON.stringify(materializeFixture.options),
  ));
  const materializedValues = materialized.elements.filter(item => ["text", "barcode", "qr-code"].includes(item.type)).map(item => item.text ?? item.data);
  if (JSON.stringify(materializedValues) !== JSON.stringify(materializeFixture.expected.recordValues)) throw new Error("WASM document materialization diverged");
  const zonePlan = JSON.parse(wasm.planZoneBatch(materializeDocument, JSON.stringify({recordCount: materializeFixture.records.length, zoneIds: materializeFixture.zoneIds})));
  if (JSON.stringify(zonePlan) !== JSON.stringify(materializeFixture.expected.plan)) throw new Error("WASM zone batch plan diverged");
  const zonePages = JSON.parse(wasm.materializeZoneBatch(materializeDocument, JSON.stringify(materializeFixture.records), JSON.stringify({...materializeFixture.options, zoneIds: materializeFixture.zoneIds})));
  if (JSON.stringify(zonePages.map(page => page.name)) !== JSON.stringify(materializeFixture.expected.pageNames)) throw new Error("WASM zone batch materialization diverged");
  let materializeError;
  try { wasm.planZoneBatch(materializeDocument, JSON.stringify({recordCount: 1, zoneIds: ["missing"]})); } catch (error) { materializeError = error; }
  if (!materializeError || materializeError.version !== 1 || materializeError.code !== "batch.unknown_zone" || materializeError.details.index !== 0) throw new Error("WASM materialization error is not structured");
  const plan = JSON.parse(wasm.renderProtocolPlan(documentJson, "m03"));
  if (plan.protocol !== "m-series" || plan.actions.length === 0) throw new Error("WASM plan diverged");
}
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
if (studio) {
  const optionPlan = JSON.parse(wasm.renderProtocolPlanWithOptions(documentJson, "m03", JSON.stringify({copies:2,density:8})));
  if (optionPlan.actions.filter(action => action.action === "command-write" && action.name === "ESC @ init").length !== 2) throw new Error("WASM copies option diverged");
  if (!optionPlan.actions.some(action => action.action === "command-write" && action.name === "GS | density" && action.bytes.join() === "29,124,8")) throw new Error("WASM density option diverged");
  const invalidName = structuredClone(fixture.document); invalidName.name = "";
  if (wasm.validateDocument(JSON.stringify(invalidName)) === "[]") throw new Error("WASM accepted empty document name");
  if (!Buffer.from(wasm.renderPng(documentJson)).subarray(0, 8).equals(Buffer.from("89504e470d0a1a0a", "hex"))) throw new Error("WASM PNG diverged");
  if (!Buffer.from(wasm.renderPdf(documentJson)).subarray(0, 8).equals(Buffer.from("%PDF-1.4"))) throw new Error("WASM PDF diverged");
  const batchPdf = wasm.renderBatchPdf(JSON.stringify([fixture.document, fixture.document]));
  const normalizedBatch = JSON.parse(wasm.normalizePdf(batchPdf, 254, false));
  if (normalizedBatch.length !== 2 || normalizedBatch[0].rasterWidth !== 80 || normalizedBatch[0].sourcePage !== 1 || normalizedBatch[1].sourcePage !== 2) throw new Error("WASM multipage PDF normalization/provenance diverged");
  const first = JSON.parse(wasm.normalizePdf(batchPdf, 254, true));
  if (first.length !== 1) throw new Error("WASM first-page PDF normalization diverged");
  let malformedRejected = false;
  try { wasm.normalizePdf(Uint8Array.from([1, 2, 3]), 72, true); } catch { malformedRejected = true; }
  if (!malformedRejected) throw new Error("WASM accepted malformed PDF");
  const sheetLayout = JSON.stringify({kind:"explicit",id:"node-sheet",paperWidthUm:20000,paperHeightUm:10000,slots:[{xUm:1000,yUm:1000,widthUm:8000,heightUm:1000}]});
  const sheetOptions = JSON.stringify({firstSlot:0,dpi:254});
  const sheetPlan = JSON.parse(wasm.planSheet(JSON.stringify({itemCount:1,labelWidthUm:8000,labelHeightUm:1000}),sheetLayout,sheetOptions));
  if (sheetPlan.pageCount !== 1 || sheetPlan.layout.slots[0].xUm !== 1000) throw new Error("WASM sheet plan diverged");
  if (!Buffer.from(wasm.buildSheetPdf(JSON.stringify([fixture.document]),sheetLayout,sheetOptions)).subarray(0,8).equals(Buffer.from("%PDF-1.4"))) throw new Error("WASM sheet PDF diverged");
  let sheetError;
  try { wasm.planSheet(JSON.stringify({itemCount:1,labelWidthUm:8000,labelHeightUm:1000}),sheetLayout,JSON.stringify({firstSlot:0,dpi:0})); } catch (error) { sheetError = error; }
  if (!sheetError || sheetError.code !== "sheet.invalid_dpi" || typeof sheetError.details !== "object") throw new Error("WASM sheet error is not structured");
  const a4 = structuredClone(fixture.document);
  a4.media = {width:210000,height:297000,unit:"micrometre",dpi:36,orientation:"portrait",printableBounds:{x:0,y:0,width:210000,height:297000},shape:"rectangle"};
  a4.elements[0].transform = {x:0,y:0,width:210000,height:297000};
  const stamps = JSON.parse(wasm.extractLaPostePdf("L24A", wasm.renderPdf(JSON.stringify(a4)), 36));
  if (stamps.length !== 24 || stamps[0].sourcePage !== 1 || stamps[0].slot !== 1 || stamps[23].slot !== 24) throw new Error("WASM La Poste PDF extraction diverged");
  // Story E2-02: the WebAssembly build plans every native plan record
  // (fixtures/thermal-plan/records.json) to the same bytes, or fails with the
  // same text. Only the plan is compared: no WebAssembly export returns the
  // head raster, which tests/thermal_plan_records.rs checks natively, and the
  // plan's raster writes carry the head raster's rows.
  if (planRecords.length < 250) throw new Error(`only ${planRecords.length} plan records`);
  for (const record of planRecords) {
    let actual;
    try {
      const text = record.call === "batch"
        ? wasm.renderProtocolBatchPlanWithOptions(JSON.stringify(record.documents.map(id => JSON.parse(planDocument(id)))), record.model, record.options)
        : wasm.renderProtocolPlanWithOptions(planDocument(record.documents[0]), record.model, record.options);
      actual = {length: Buffer.byteLength(text), sha256: require("node:crypto").createHash("sha256").update(text).digest("hex")};
    } catch (error) {
      actual = {error: String(error)};
    }
    if (actual.error !== record.plan.error || actual.length !== record.plan.length || actual.sha256 !== record.plan.sha256) throw new Error(`WASM plan record diverged: ${record.name}: ${JSON.stringify(actual)}`);
  }
  // Story E2-09: renderMonoPage for each document, then plan with the record's
  // options (`batch: true` for the batch call), gives every plan record the
  // same plan text or error text as the export that renders and plans in one
  // call. Each page crosses as a Uint8Array.
  for (const record of planRecords) {
    let actual;
    try {
      const pages = record.documents.map(id => {
        const page = wasm.renderMonoPage(planDocument(id));
        if (page.kind !== "mono" || !(page.pixels instanceof Uint8Array) || page.pixels.length !== Math.ceil(page.width / 8) * page.height || typeof page.media?.continuous !== "boolean") throw new Error(`renderMonoPage page shape: ${record.name}`);
        return page;
      });
      const options = record.call === "batch" ? JSON.stringify({...JSON.parse(record.options), batch: true}) : record.options;
      actual = planText(wasm.plan(record.model, pages, options));
    } catch (error) {
      if (String(error).startsWith("Error: renderMonoPage page shape")) throw error;
      actual = {error: String(error)};
    }
    if (actual.error !== record.plan.error || actual.length !== record.plan.length || actual.sha256 !== record.plan.sha256) throw new Error(`WASM page plan diverged: ${record.name}: ${JSON.stringify(actual)}`);
  }
}
// The printer side alone: the recorded pages of fixtures/protocol/page-plans.json
// plan to the recorded plan, and on the full module renderMonoPage gives each
// page as recorded.
const pagePlans = JSON.parse(fs.readFileSync(path.join(__dirname, "../../fixtures/protocol/page-plans.json"), "utf8")).cases;
const recordedPage = page => ({kind: "mono", width: page.raster.width, height: page.raster.height, dpi: page.dpi, pixels: new Uint8Array(Buffer.from(page.raster.packedMsbBase64, "base64")), media: page.media});
for (const test of pagePlans) {
  const pages = test.pages.map(page => {
    const recorded = recordedPage(page);
    if (studio) {
      const rendered = wasm.renderMonoPage(planDocument(page.document));
      if (!Buffer.from(rendered.pixels).equals(Buffer.from(recorded.pixels)) || rendered.width !== page.raster.width || rendered.height !== page.raster.height || rendered.dpi !== page.dpi || JSON.stringify(rendered.media) !== JSON.stringify(page.media)) throw new Error(`renderMonoPage diverged from page-plans.json: ${test.name}: ${page.document}`);
    }
    return recorded;
  });
  const options = test.call === "batch" ? JSON.stringify({...JSON.parse(test.options), batch: true}) : test.options;
  let actual;
  try { actual = planText(wasm.plan(test.model, pages, options)); } catch (error) { actual = {error: String(error)}; }
  if (actual.error !== test.plan.error || actual.length !== test.plan.length || actual.sha256 !== test.plan.sha256) throw new Error(`WASM page-plans.json case diverged: ${test.name}: ${JSON.stringify(actual)}`);
}
// plan reads each page from JavaScript and refuses what is not a packed mono page.
const goodPage = studio ? wasm.renderMonoPage(documentJson) : recordedPage(pagePlans.find(test => test.model === "m03" && test.call === "single").pages[0]);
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
if (studio && wasm.plan("m03", [goodPage], "{}") !== wasm.renderProtocolPlanWithOptions(documentJson, "m03", "{}")) throw new Error("plan of one page diverged");
if (!studio && JSON.parse(wasm.plan("m03", [goodPage], "{}")).protocol !== "m-series") throw new Error("plan of one page failed");
// Story E2-09: parseStatus decodes each reply of tests/fixtures/status-frames.json
// as the editor composes parseBrotherStatus or parsePhomemoStatus with
// matchMedia today (mb-studio printer-sdk-adapter.ts), key order included,
// without the editor's `raw` frames.
const definitions = JSON.parse(wasm.printerCapabilities());
const composeStatus = (model, frames) => {
  const protocol = definitions.find(printer => printer.id === model).protocol;
  if (protocol === "brother") {
    const status = JSON.parse(wasm.parseBrotherStatus(frames[frames.length - 1]));
    const media = JSON.parse(wasm.matchMedia(model, status.mediaWidthMm ?? 0, status.mediaLengthMm ?? 0));
    return {protocol, ...status, media: media ?? undefined};
  }
  return {protocol, ...JSON.parse(wasm.parsePhomemoStatus(JSON.stringify(frames.map(frame => [...frame]))))};
};
const statusFixture = JSON.parse(fs.readFileSync(path.join(__dirname, "tests/fixtures/status-frames.json"), "utf8"));
let namedMedia = 0;
for (const test of statusFixture.cases) {
  const frames = test.frames.map(frame => new Uint8Array(Buffer.from(frame, "hex")));
  let expected, actual;
  try { expected = JSON.stringify(composeStatus(test.model, frames)); } catch (error) { expected = String(error); }
  // Parsed and written again, so that 62.0 from Rust reads as JavaScript's 62.
  try { actual = JSON.stringify(JSON.parse(wasm.parseStatus(test.model, frames))); } catch (error) { actual = String(error); }
  if (actual !== expected) throw new Error(`parseStatus diverged: ${test.name}: ${actual} != ${expected}`);
  if (actual.includes('"media":{')) namedMedia += 1;
}
if (namedMedia < 2) throw new Error(`parseStatus named the media of only ${namedMedia} replies`);
console.log(`Node/WASM shared fixture equivalence passed (${studio ? "full" : "printers-only"} module)`);
