// SPDX-License-Identifier: AGPL-3.0-or-later
// The Studio module's Node equivalence tests (story E2-12): the Studio half of
// the printer module's wasm-node-equivalence.cjs, on the shared fixtures.
//
// usage: node wasm-node-equivalence.cjs <studio node bindings> [<printer node bindings>]
//
// With the printer module's bindings as well, it prints every document record
// of fixtures/thermal-plan/records.json across the split, as the editor does
// from story E2-18: renderMonoPage here, then plan in the printer module.
const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");
const wasm = require(path.resolve(process.argv[2]));
const printer = process.argv[3] ? require(path.resolve(process.argv[3])) : undefined;
const root = path.join(__dirname, "../..");
const readJson = file => JSON.parse(fs.readFileSync(path.join(root, file), "utf8"));
const sha256 = bytes => crypto.createHash("sha256").update(bytes).digest("hex");

// The module exports the 17 Studio functions and nothing of the printer side.
const studioExports = [
  "buildInfo", "buildSheetPdf", "evaluateTemplate", "evaluateTemplateContext", "extractLaPostePdf",
  "materializeRecord", "materializeZoneBatch", "measureDocument", "normalizePdf", "planSheet", "planZoneBatch",
  "renderBatchPdf", "renderMonoPage", "renderPacked", "renderPdf", "renderPng", "validateDocument",
];
const exported = Object.keys(wasm).filter(name => typeof wasm[name] === "function").sort();
if (JSON.stringify(exported) !== JSON.stringify(studioExports)) throw new Error(`Studio exports diverged: ${exported.join(", ")}`);
const info = JSON.parse(wasm.buildInfo());
if (info.name !== "mb-studio-wasm" || typeof info.version !== "string" || typeof info.commit !== "string" || typeof info.dirty !== "boolean" || "protocolSourceCommit" in info) throw new Error(`buildInfo diverged: ${JSON.stringify(info)}`);

const fixture = readJson("fixtures/wasm/equivalence.json");
const documentJson = JSON.stringify(fixture.document);
if (wasm.validateDocument(documentJson) !== "[]") throw new Error("WASM validation diverged");
for (const name of fs.readdirSync(path.join(root, "fixtures/v4/invalid-semantic"))) {
  const invalid = fs.readFileSync(path.join(root, "fixtures/v4/invalid-semantic", name), "utf8");
  if (wasm.validateDocument(invalid) === "[]") throw new Error(`WASM accepted semantic fixture ${name}`);
}
const invalidName = structuredClone(fixture.document); invalidName.name = "";
if (wasm.validateDocument(JSON.stringify(invalidName)) === "[]") throw new Error("WASM accepted empty document name");
const packed = Buffer.from(wasm.renderPacked(documentJson)).toString("hex");
if (packed !== fixture.expectedPackedHex) throw new Error(`WASM raster diverged: ${packed}`);
const renderGoldens = readJson("fixtures/wasm/render-goldens.json");
for (const test of renderGoldens.cases) {
  const bytes = Buffer.from(wasm.renderPacked(JSON.stringify(test.document)));
  if (bytes.length !== test.expectedPackedLength || sha256(bytes) !== test.expectedPackedSha256) throw new Error(`WASM broad render golden diverged: ${test.name}`);
}
if (wasm.evaluateTemplate("{{name|trim|upper}}", '{"name":" mb "}') !== "MB") throw new Error("WASM template diverged");
for (const test of readJson("fixtures/template/corpus.json").cases) {
  try {
    const actual = wasm.evaluateTemplateContext(test.template, JSON.stringify(test.fields), test.locale, test.date);
    if (test.error || actual !== test.output) throw new Error(`${test.name}: ${actual}`);
  } catch (error) {
    if (!test.error || !String(error).includes(test.error)) throw error;
  }
}
const materializeFixture = readJson("crates/mb-studio-render/fixtures/materialize/parity.json");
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
if (!Buffer.from(wasm.renderPng(documentJson)).subarray(0, 8).equals(Buffer.from("89504e470d0a1a0a", "hex"))) throw new Error("WASM PNG diverged");
if (!Buffer.from(wasm.renderPdf(documentJson)).subarray(0, 8).equals(Buffer.from("%PDF-1.4"))) throw new Error("WASM PDF diverged");
const measurement = JSON.parse(wasm.measureDocument(documentJson));
if (measurement.layoutVersion !== "mb-printer-layout-v1" || !Array.isArray(measurement.elements)) throw new Error("WASM measurement diverged");
const batchPdf = wasm.renderBatchPdf(JSON.stringify([fixture.document, fixture.document]));
const normalizedBatch = JSON.parse(wasm.normalizePdf(batchPdf, 254, false));
if (normalizedBatch.length !== 2 || normalizedBatch[0].rasterWidth !== 80 || normalizedBatch[0].sourcePage !== 1 || normalizedBatch[1].sourcePage !== 2) throw new Error("WASM multipage PDF normalization/provenance diverged");
if (JSON.parse(wasm.normalizePdf(batchPdf, 254, true)).length !== 1) throw new Error("WASM first-page PDF normalization diverged");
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

// renderMonoPage: the page each document of the E2-02 records prints from is
// its render packed, as renderPacked gives it, with its dpi and media, and a
// document that does not render fails with renderPacked's text.
const planRecords = readJson("fixtures/thermal-plan/records.json").records;
const planDocument = id => {
  const [set, name] = id.split("/");
  if (set === "golden") return JSON.stringify(renderGoldens.cases.find(test => test.name === name).document);
  const file = {
    v5: `tools/convert-v5/fixtures/v5/${name}.thermal-input.json`,
    "thermal-plan": `fixtures/thermal-plan/${name}.json`,
    derived: `fixtures/thermal-plan/derived/${name}.json`,
  }[set];
  if (!file) throw new Error(`unknown plan record document ${id}`);
  return fs.readFileSync(path.join(root, file), "utf8");
};
if (planRecords.length < 250) throw new Error(`only ${planRecords.length} plan records`);
const pages = new Map();
for (const id of new Set(planRecords.flatMap(record => record.documents))) {
  const text = planDocument(id);
  const media = JSON.parse(text).media;
  let page, error, packedBytes, packedError;
  try { page = wasm.renderMonoPage(text); } catch (caught) { error = String(caught); }
  try { packedBytes = wasm.renderPacked(text); } catch (caught) { packedError = String(caught); }
  if (error !== undefined) {
    if (error !== packedError) throw new Error(`renderMonoPage error diverged: ${id}: ${error} != ${packedError}`);
    pages.set(id, {error});
    continue;
  }
  if (page.kind !== "mono" || !(page.pixels instanceof Uint8Array) || page.pixels.length !== Math.ceil(page.width / 8) * page.height) throw new Error(`renderMonoPage page shape: ${id}`);
  if (!Buffer.from(page.pixels).equals(Buffer.from(packedBytes))) throw new Error(`renderMonoPage pixels diverged from renderPacked: ${id}`);
  if (page.dpi !== media.dpi || JSON.stringify(page.media) !== JSON.stringify({widthUm: media.width, heightUm: media.height, continuous: media.continuous === true})) throw new Error(`renderMonoPage media diverged: ${id}`);
  pages.set(id, {page});
}
try {
  wasm.renderMonoPage(" ".repeat(16 * 1024 * 1024 + 1));
  throw new Error("renderMonoPage accepted an oversized document");
} catch (error) {
  if (String(error) !== "request exceeds encoded input limit") throw error;
}

// Across the split, with the printer module: renderMonoPage here, then plan
// there, gives every record its plan text or error text.
if (printer) {
  let planned = 0;
  for (const record of planRecords) {
    let actual;
    const rendered = record.documents.map(id => pages.get(id));
    const failed = rendered.find(entry => entry.error !== undefined);
    if (failed) actual = {error: failed.error};
    else {
      const options = record.call === "batch" ? JSON.stringify({...JSON.parse(record.options), batch: true}) : record.options;
      try {
        const text = printer.plan(record.model, rendered.map(entry => entry.page), options);
        actual = {length: Buffer.byteLength(text), sha256: sha256(text)};
        planned += 1;
      } catch (error) {
        actual = {error: String(error)};
      }
    }
    if (actual.error !== record.plan.error || actual.length !== record.plan.length || actual.sha256 !== record.plan.sha256) throw new Error(`plan of Studio pages diverged: ${record.name}: ${JSON.stringify(actual)}`);
  }
  console.log(`Studio pages planned by the printer module: ${planRecords.length} records, ${planned} plans`);
}
console.log("Node/WASM Studio fixture equivalence passed");
