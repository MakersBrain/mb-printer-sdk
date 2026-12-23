// SPDX-License-Identifier: AGPL-3.0-or-later
//! The printer-side limits: their defaults and the plan calls that read them.
//!
//! The document limits, `ProcessingLimits`, and the wrappers that planned
//! within their printer part left this crate with the document code (story
//! E2-11). The tests named for them check what is left of what they checked.
use mb_printer_core::{capabilities, limits::PlanLimits, protocol};

/// The defaults are the values the printer part of `ProcessingLimits` had.
#[test]
fn defaults_keep_the_values_of_the_processing_limits() {
    let expected = PlanLimits {
        max_copies: 1_000,
        max_plan_actions: 100_000,
        max_plan_bytes: 128 * 1024 * 1024,
        max_page_pixels: 100_000_000,
        max_total_pixels: 400_000_000,
        max_status_frames: 100_000,
        max_status_bytes: 8 * 1024 * 1024,
        max_batch_pages: 1_000,
    };
    assert_eq!(PlanLimits::default(), expected);
}

fn raster() -> protocol::Raster {
    protocol::Raster {
        width_bytes: 1,
        height: 1,
        data: vec![0],
    }
}

#[test]
fn plan_with_rejects_copy_action_and_owned_byte_limits_before_expansion() {
    let printer = capabilities::by_id("m03").unwrap();
    let options = protocol::Options {
        copies: 2,
        ..Default::default()
    };
    let cases = [
        (
            PlanLimits {
                max_copies: 1,
                ..PlanLimits::default()
            },
            "copies",
        ),
        (
            PlanLimits {
                max_plan_actions: 2,
                ..PlanLimits::default()
            },
            "actions",
        ),
        (
            PlanLimits {
                max_plan_bytes: 1,
                ..PlanLimits::default()
            },
            "owned bytes",
        ),
    ];
    for (limits, limit) in cases {
        assert_eq!(
            protocol::plan_with(&printer, &raster(), &options, &limits),
            Err(protocol::PlanError::Limit(limit))
        );
    }
}

#[test]
fn plan_with_defaults_is_plan() {
    let printer = capabilities::by_id("m03").unwrap();
    let options = protocol::Options::default();
    assert_eq!(
        protocol::plan_with(&printer, &raster(), &options, &PlanLimits::default()),
        protocol::plan(&printer, &raster(), &options)
    );
}

fn brother_batch() -> (
    capabilities::PrinterDefinition,
    Vec<protocol::Raster>,
    protocol::Options,
) {
    let printer = capabilities::by_id("ql-1100").unwrap();
    let head = printer.width_px().unwrap();
    let width_bytes = u16::try_from(head.div_ceil(8)).unwrap();
    let rasters = (1..=2)
        .map(|height| protocol::Raster {
            width_bytes,
            height,
            data: vec![0; usize::from(width_bytes) * height as usize],
        })
        .collect();
    let options = protocol::Options {
        brother_media: Some(protocol::BrotherMedia {
            width_mm: 62,
            length_mm: 29,
            continuous: false,
            feed_margin: 0,
        }),
        ..Default::default()
    };
    (printer, rasters, options)
}

/// Named for `plan_batch_with_limits`, gone with the document limits: the
/// batch plans within the default limits and a tight action limit refuses it.
#[test]
fn plan_batch_with_limits_wraps_plan_batch_with() {
    let (printer, rasters, options) = brother_batch();
    let plan = protocol::plan_batch_with(&printer, &rasters, &options, &PlanLimits::default());
    assert!(plan.is_ok(), "{plan:?}");

    let tight = PlanLimits {
        max_plan_actions: 3,
        ..PlanLimits::default()
    };
    assert_eq!(
        protocol::plan_batch_with(&printer, &rasters, &options, &tight),
        Err(protocol::PlanError::Limit("actions"))
    );
}

/// Named for `plan_with_limits`, gone with the document limits: a copy limit
/// refuses the job, and the default limits plan as `plan` does.
#[test]
fn plan_with_limits_wraps_plan_with() {
    let printer = capabilities::by_id("m03").unwrap();
    let options = protocol::Options {
        copies: 3,
        ..Default::default()
    };
    let limits = PlanLimits {
        max_copies: 2,
        ..PlanLimits::default()
    };
    assert_eq!(
        protocol::plan_with(&printer, &raster(), &options, &limits),
        Err(protocol::PlanError::Limit("copies"))
    );
    let options = protocol::Options::default();
    assert_eq!(
        protocol::plan_with(&printer, &raster(), &options, &PlanLimits::default()),
        protocol::plan(&printer, &raster(), &options)
    );
}
