// SPDX-License-Identifier: AGPL-3.0-or-later
import fs from "node:fs";
import Ajv2020 from "ajv/dist/2020.js";
const read = (path) => JSON.parse(fs.readFileSync(new URL(path, import.meta.url), "utf8"));
const ajv = () => new Ajv2020({ strict: true, allErrors: true });
const validateV4 = ajv().compile(read("../../schema/mb-label-v4.schema.json"));
const validate = ajv().compile(read("../../schema/mb-label-v5.schema.json"));
// v4 documents stay valid under v5, which only adds optional fields.
for (const check of [validateV4, validate]) {
  if (!check(read("../../fixtures/v4/valid/all-elements.json"))) throw new Error(JSON.stringify(check.errors));
  if (check(read("../../fixtures/v4/invalid/unknown-element-field.json"))) throw new Error("invalid corpus document passed schema");
}
if (!validate(read("../../fixtures/v5/valid/all-elements.json"))) throw new Error(JSON.stringify(validate.errors));
if (validateV4(read("../../fixtures/v5/valid/all-elements.json"))) throw new Error("v5 document passed the v4 schema");
for (const folder of ["v4", "v5"]) {
  for (const name of fs.readdirSync(new URL(`../../fixtures/${folder}/invalid-semantic/`, import.meta.url))) {
    const document = read(`../../fixtures/${folder}/invalid-semantic/${name}`);
    if (!validate(document)) throw new Error(`semantic fixture ${folder}/${name} must remain schema-valid: ${JSON.stringify(validate.errors)}`);
  }
}
