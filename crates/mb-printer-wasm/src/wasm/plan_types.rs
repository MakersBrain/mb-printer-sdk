// SPDX-License-Identifier: AGPL-3.0-or-later
//! The TypeScript types of the plans that `plan` and `statusPlan` return and
//! of the error every export rejects with (story E2-37). They are declared
//! here and not in `bindings.rs`, whose `#[wasm_bindgen]` items are all
//! exported functions (`tests/engine_api.rs` reads them).
use wasm_bindgen::prelude::*;

#[wasm_bindgen(typescript_custom_section)]
const PLAN_TYPES: &str = r#"
/** A response check of a protocol plan. */
export type ResponseValidation =
    | "any-notification"
    | "phomemo-notification"
    | "brother-status32"
    | "brother-objbrnet"
    | "brother-wifi-scan"
    | "brother-system-report";

/**
 * One action of a protocol plan, as the plan JSON names it, with each write's bytes as a `Uint8Array`. `executePlan`
 * takes the plan JSON, where they are arrays of numbers.
 */
export type ProtocolPlanAction =
    | { action: "job-boundary"; kind: "start" | "end" }
    | { action: "subscribe-notifications" }
    | { action: "command-write"; name: string; bytes: Uint8Array; atomic: boolean }
    | { action: "raster-write"; bytes: Uint8Array; logical_chunk: number; delay_after_each_physical_write_ms: number }
    | { action: "delay"; milliseconds: number }
    | { action: "wait-for-response"; timeout_ms: number; fallback_delay_ms: number; validation: ResponseValidation }
    | {
          action: "collect-response";
          timeout_ms: number;
          idle_timeout_ms: number;
          maximum_bytes: number;
          validation: ResponseValidation;
      };

/** The plan `plan` returns: the keys of the plan JSON, in its order. */
export interface ProtocolPlan {
    protocol: string;
    source_commit: string;
    actions: ProtocolPlanAction[];
}

/** The plan `statusPlan` returns: its actions, then its protocol, without a source commit. */
export interface StatusPlan {
    actions: ProtocolPlanAction[];
    protocol: string;
}

/** Where an error is: indices and a JSON pointer of property names, never a value from the request. */
export interface PrinterErrorDetails {
    item?: number;
    page?: number;
    action?: number;
    field?: string;
}

/**
 * The safe wire error of section 8.2 of the architecture review plan, which every export rejects with: a plain
 * object of `version` 1, a dotted lower-case `code` and the code's fixed English `message`. The codes and their
 * messages are in `fixtures/printer-errors.json` of mb-printer-sdk.
 */
export interface PrinterError {
    version: 1;
    code: string;
    message: string;
    details?: PrinterErrorDetails;
}
"#;
