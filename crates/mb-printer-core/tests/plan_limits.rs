// SPDX-License-Identifier: AGPL-3.0-or-later
//! The printer-side limits: their defaults, the printer part of the document
//! limits and the plan calls that read them.
use mb_printer_core::{
    capabilities,
    limits::{PlanLimits, ProcessingLimits},
    protocol,
};

#[test]
fn defaults_keep_the_values_of_the_processing_limits() {
    let processing = ProcessingLimits::default();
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
    assert_eq!(processing.plan_limits(), expected);
    assert_eq!(PlanLimits::default(), expected);
}

#[test]
fn plan_limits_take_each_field_from_its_processing_limit() {
    let processing = ProcessingLimits {
        max_copies: 7,
        max_plan_actions: 11,
        max_plan_bytes: 13,
        max_canvas_pixels: 17,
        max_total_pixels: 19,
        max_resource_bytes: 23,
        ..ProcessingLimits::default()
    };
    assert_eq!(
        processing.plan_limits(),
        PlanLimits {
            max_copies: 7,
            max_plan_actions: 11,
            max_plan_bytes: 13,
            max_page_pixels: 17,
            max_total_pixels: 19,
            max_status_frames: 11,
            max_status_bytes: 23,
            max_batch_pages: 1_000,
        }
    );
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

#[test]
fn plan_batch_with_limits_wraps_plan_batch_with() {
    let (printer, rasters, options) = brother_batch();
    let processing = ProcessingLimits::default();
    let plan = protocol::plan_batch_with(&printer, &rasters, &options, &PlanLimits::default());
    assert!(plan.is_ok(), "{plan:?}");
    assert_eq!(
        protocol::plan_batch_with_limits(&printer, &rasters, &options, &processing),
        plan
    );

    let tight = ProcessingLimits {
        max_plan_actions: 3,
        ..ProcessingLimits::default()
    };
    assert_eq!(
        protocol::plan_batch_with_limits(&printer, &rasters, &options, &tight),
        Err(protocol::PlanError::Limit("actions"))
    );
    assert_eq!(
        protocol::plan_batch_with(&printer, &rasters, &options, &tight.plan_limits()),
        Err(protocol::PlanError::Limit("actions"))
    );
}

#[test]
fn plan_with_limits_wraps_plan_with() {
    let printer = capabilities::by_id("m03").unwrap();
    let options = protocol::Options {
        copies: 3,
        ..Default::default()
    };
    let processing = ProcessingLimits {
        max_copies: 2,
        ..ProcessingLimits::default()
    };
    assert_eq!(
        protocol::plan_with_limits(&printer, &raster(), &options, &processing),
        protocol::plan_with(&printer, &raster(), &options, &processing.plan_limits())
    );
    let options = protocol::Options::default();
    assert_eq!(
        protocol::plan_with_limits(&printer, &raster(), &options, &ProcessingLimits::default()),
        protocol::plan(&printer, &raster(), &options)
    );
}
