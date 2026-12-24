// SPDX-License-Identifier: AGPL-3.0-or-later
//! The printer side, from pages alone: every page of
//! `fixtures/protocol/page-plans.json` (story E2-02) fitted to its printer's
//! head gives the head raster the editor's print path records for it
//! (story E2-07), and every case planned from its pages gives the plan the
//! editor's print path records for it (story E2-08).
use base64::Engine as _;
use mb_printer_core::{
    capabilities,
    limits::PlanLimits,
    page::{self, ContinuousJobOptions, JobOptions, MediaSpec, PageError},
    protocol,
    raster::{MonoRaster, PackedMonoRaster},
};
use serde::Deserialize;
use sha2::{Digest, Sha256};

#[derive(Deserialize)]
struct File {
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    call: String,
    model: String,
    options: String,
    pages: Vec<Page>,
    plan: Plan,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Plan {
    Done { length: usize, sha256: String },
    Failed { error: String },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    document: String,
    dpi: u16,
    media: MediaSpec,
    raster: Raster,
    head: Head,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Raster {
    width: u32,
    height: u32,
    sha256: String,
    packed_msb_base64: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Head {
    #[serde(rename_all = "camelCase")]
    Done {
        width_bytes: u16,
        height: u32,
        sha256: String,
    },
    Failed {
        error: String,
    },
}

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn cases() -> Vec<Case> {
    let file: File =
        serde_json::from_str(include_str!("../fixtures/protocol/page-plans.json")).unwrap();
    file.cases
}

fn packed(raster: &Raster) -> PackedMonoRaster {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&raster.packed_msb_base64)
        .unwrap();
    assert_eq!(sha256(&bytes), raster.sha256);
    PackedMonoRaster::try_new(raster.width, raster.height, bytes, u64::MAX).unwrap()
}

/// The text the editor's print path gives for a page error: a head fitting
/// error as the glue of mb-printer-wasm maps it (`print_path_error`), the
/// others as they are.
fn print_path_text(error: &PageError) -> String {
    match error {
        PageError::MediaDependentHeadWidth => format!("unsupported resource element: {error}"),
        PageError::InvalidPage | PageError::TooLarge => "canvas is too large".into(),
        error => error.to_string(),
    }
}

fn page_of(recorded: &Page) -> page::Page {
    page::Page {
        raster: packed(&recorded.raster),
        dpi: recorded.dpi,
        media: recorded.media,
    }
}

/// The printer limits of the WebAssembly print exports, which recorded the
/// plans: the defaults with the plan's owned bytes capped at a quarter of
/// the 128 MiB output, because a JSON byte array can take four bytes a byte.
fn export_limits() -> PlanLimits {
    PlanLimits {
        max_plan_bytes: 32 * 1024 * 1024,
        ..PlanLimits::default()
    }
}

/// The plan JSON's length and SHA-256, as the records keep them.
fn plan_text(plan: &protocol::Plan) -> (usize, String) {
    let text = serde_json::to_string(plan).unwrap();
    (text.len(), sha256(text.as_bytes()))
}

fn job(options: &str, batch: bool) -> JobOptions {
    let mut job = JobOptions::from_json(options).unwrap();
    job.batch = batch;
    job
}

#[test]
fn every_recorded_page_fits_to_its_recorded_head_raster() {
    let mut fitted = 0;
    let mut refused = 0;
    for case in cases() {
        let printer = capabilities::by_id(&case.model).unwrap();
        for recorded in &case.pages {
            let what = format!("{} / {}", case.name, recorded.document);
            let page = page::Page {
                raster: packed(&recorded.raster),
                dpi: recorded.dpi,
                media: recorded.media,
            };
            // The fitting does not read the dpi: a 203 dpi page goes to the
            // 300 dpi M02 Pro unscaled, as the editor prints it today.
            let result = page::fit_to_head(
                &page.raster.unpack(),
                &printer,
                &page.media,
                &PlanLimits::default(),
            );
            match (&recorded.head, result) {
                (
                    Head::Done {
                        width_bytes,
                        height,
                        sha256: hash,
                    },
                    Ok(raster),
                ) => {
                    assert_eq!(raster.width_bytes, *width_bytes, "{what}");
                    assert_eq!(raster.height, *height, "{what}");
                    assert_eq!(sha256(&raster.data), *hash, "{what}");
                    fitted += 1;
                }
                (Head::Failed { error }, Err(actual)) => {
                    assert_eq!(print_path_text(&actual), *error, "{what}");
                    refused += 1;
                }
                (Head::Done { .. }, Err(error)) => panic!("{what}: refused with {error}"),
                (Head::Failed { error }, Ok(_)) => panic!("{what}: fitted, recorded {error}"),
            }
        }
    }
    // Twelve cases, two of them batches of two pages; the D-series head
    // depends on the media.
    assert_eq!((fitted, refused), (13, 1));
}

#[test]
fn unpack_gives_back_the_rows_pack_msb_packed() {
    for case in cases() {
        for recorded in &case.pages {
            let packed = packed(&recorded.raster);
            let mono = packed.unpack();
            assert_eq!((mono.width, mono.height), (packed.width(), packed.height()));
            mono.validate().unwrap();
            assert_eq!(mono.pack_msb().unwrap(), packed.bytes(), "{}", case.name);
        }
    }
    // The padding bits at the end of a row are not pixels.
    let padded = PackedMonoRaster::try_new(3, 2, vec![0b1011_1111, 0b0100_0001], 6).unwrap();
    assert_eq!(padded.unpack().pixels, [1, 0, 1, 0, 1, 0]);
}

#[test]
fn the_page_limits_bound_the_fitted_page() {
    let printer = capabilities::by_id("m110").unwrap();
    let media = MediaSpec {
        width_um: 30_000,
        height_um: 20_000,
        continuous: false,
    };
    let page = MonoRaster::try_new(240, 160, u64::MAX).unwrap();
    let head = u64::from(printer.width_px().unwrap()) * 160;
    let within = PlanLimits {
        max_page_pixels: head,
        max_total_pixels: head,
        ..PlanLimits::default()
    };
    assert!(page::fit_to_head(&page, &printer, &media, &within).is_ok());
    for limits in [
        PlanLimits {
            max_page_pixels: head - 1,
            ..within
        },
        PlanLimits {
            max_total_pixels: head - 1,
            ..within
        },
    ] {
        assert_eq!(
            page::fit_to_head(&page, &printer, &media, &limits).err(),
            Some(PageError::TooLarge)
        );
    }
}

#[test]
fn a_page_wider_than_the_head_is_too_large() {
    // The M110's head is 48 bytes, 384 dots, and it has no printable strip
    // to resample into, so a page wider than 384 dots cannot be placed on it.
    let printer = capabilities::by_id("m110").unwrap();
    assert_eq!(printer.width_px(), Some(384));
    let media = MediaSpec {
        width_um: 50_000,
        height_um: 20_000,
        continuous: false,
    };
    for width in [385, 400] {
        let page = MonoRaster::try_new(width, 160, u64::MAX).unwrap();
        assert_eq!(
            page::fit_to_head(&page, &printer, &media, &PlanLimits::default()).err(),
            Some(PageError::TooLarge),
            "{width} dots"
        );
    }
    let page = MonoRaster::try_new(384, 160, u64::MAX).unwrap();
    let head = page::fit_to_head(&page, &printer, &media, &PlanLimits::default()).unwrap();
    assert_eq!((head.width_bytes, head.height), (48, 160));
}

#[test]
fn a_page_whose_pixels_do_not_match_its_size_is_refused() {
    let printer = capabilities::by_id("m110").unwrap();
    let media = MediaSpec {
        width_um: 30_000,
        height_um: 20_000,
        continuous: false,
    };
    let short = MonoRaster {
        width: 240,
        height: 160,
        pixels: vec![0; 240 * 159],
    };
    let grey = MonoRaster {
        width: 2,
        height: 1,
        pixels: vec![0, 2],
    };
    for page in [short, grey] {
        assert_eq!(
            page::fit_to_head(&page, &printer, &media, &PlanLimits::default()).err(),
            Some(PageError::InvalidPage)
        );
    }
}

#[test]
fn media_spec_reads_the_media_of_page_plans_json() {
    let media: MediaSpec =
        serde_json::from_str(r#"{"widthUm":61500,"heightUm":29500,"continuous":false}"#).unwrap();
    assert_eq!(
        media,
        MediaSpec {
            width_um: 61_500,
            height_um: 29_500,
            continuous: false,
        }
    );
    assert!(
        serde_json::from_str::<MediaSpec>(
            r#"{"widthUm":1,"heightUm":1,"continuous":false,"dpi":203}"#
        )
        .is_err()
    );
}

#[test]
fn every_recorded_case_plans_from_its_pages_alone() {
    let mut planned = 0;
    let mut refused = 0;
    for case in cases() {
        let printer = capabilities::by_id(&case.model).unwrap();
        let pages: Vec<page::Page> = case.pages.iter().map(page_of).collect();
        let batch = match case.call.as_str() {
            "single" => false,
            "batch" => true,
            call => panic!("{}: call {call}", case.name),
        };
        let result = page::plan_pages(
            &printer,
            &pages,
            &job(&case.options, batch),
            &export_limits(),
        );
        match (&case.plan, result) {
            (
                Plan::Done {
                    length,
                    sha256: hash,
                },
                Ok(plan),
            ) => {
                assert_eq!(plan_text(&plan), (*length, hash.clone()), "{}", case.name);
                planned += 1;
            }
            (Plan::Failed { error }, Err(actual)) => {
                assert_eq!(print_path_text(&actual), *error, "{}", case.name);
                refused += 1;
            }
            (Plan::Done { .. }, Err(error)) => panic!("{}: refused with {error}", case.name),
            (Plan::Failed { error }, Ok(_)) => panic!("{}: planned, recorded {error}", case.name),
        }
    }
    // Ten single pages, one of them on the D-series, whose head depends on
    // the media, and two batches of two pages.
    assert_eq!((planned, refused), (11, 1));
}

/// The plan of the record `batch-copies-2 thermal-plan/dk-near-62x29
/// ql-1110nwb` of mb-studio-sdk's `fixtures/thermal-plan/records.json`: the
/// batch call with that one document and two copies. It is copied here
/// because this test also runs from the packaged crate, and the records left
/// this repository with the Studio code (story E2-22). mb-studio-sdk's
/// `crates/mb-studio-render/tests/thermal_plan.rs` keeps that record equal to
/// the output of the mb-printer-core revision it pins.
const DK_NEAR_BATCH_OF_ONE: (usize, &str) = (
    41_360,
    "ba80520e29c632e954dcfca04c20607fcac9dd0e5c693250606fdf56c7b5cdf0",
);

/// The media width and length in millimetres of each Brother print
/// information command of a plan.
fn brother_media(plan: &protocol::Plan) -> Vec<(u8, u8)> {
    plan.actions
        .iter()
        .filter_map(|action| match action {
            protocol::Action::CommandWrite { name, bytes, .. }
                if name == "ESC i z print information" =>
            {
                Some((bytes[5], bytes[6]))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn a_batch_of_one_page_plans_as_the_batch_path_not_the_single_path() {
    // The 61.5 x 29.5 mm label: the single path takes it for the 62 x 29 mm
    // DK label, the batch path sends its own size rounded, 62 x 30 mm.
    let case = cases()
        .into_iter()
        .find(|case| case.name == "defaults thermal-plan/dk-near-62x29 ql-1110nwb")
        .unwrap();
    let printer = capabilities::by_id("ql-1110nwb").unwrap();
    let pages = [page_of(&case.pages[0])];
    let options = r#"{"copies":2,"streaming":false,"lzo":false}"#;
    let batch = page::plan_pages(&printer, &pages, &job(options, true), &export_limits()).unwrap();
    assert_eq!(
        plan_text(&batch),
        (DK_NEAR_BATCH_OF_ONE.0, DK_NEAR_BATCH_OF_ONE.1.to_owned())
    );
    assert_eq!(brother_media(&batch), [(62, 30), (62, 30)]);
    let single =
        page::plan_pages(&printer, &pages, &job(options, false), &export_limits()).unwrap();
    assert_ne!(plan_text(&single), plan_text(&batch));
    assert_eq!(brother_media(&single), [(62, 29), (62, 29)]);
}

/// A blank page of `width` x `height` dots on `media`.
fn blank(width: u32, height: u32, dpi: u16, media: MediaSpec) -> page::Page {
    page::Page {
        raster: PackedMonoRaster::from_mono(
            &MonoRaster::try_new(width, height, u64::MAX).unwrap(),
            u64::MAX,
        )
        .unwrap(),
        dpi,
        media,
    }
}

const DIE_CUT: MediaSpec = MediaSpec {
    width_um: 62_000,
    height_um: 29_000,
    continuous: false,
};

const ROLL: MediaSpec = MediaSpec {
    width_um: 62_000,
    height_um: 100_000,
    continuous: true,
};

#[test]
fn the_batch_checks_read_each_page_and_keep_their_texts() {
    let brother = capabilities::by_id("ql-1110nwb").unwrap();
    let label = blank(696, 271, 300, DIE_CUT);
    let plan = |printer: &capabilities::PrinterDefinition, pages: &[page::Page], options: &str| {
        page::plan_pages(printer, pages, &job(options, true), &export_limits())
    };
    assert!(plan(&brother, &[label.clone(), label.clone()], "{}").is_ok());

    assert_eq!(
        plan(&brother, &[], "{}").err(),
        Some(PageError::BatchPageCount)
    );
    let few = PlanLimits {
        max_batch_pages: 2,
        ..export_limits()
    };
    let three = [label.clone(), label.clone(), label.clone()];
    assert_eq!(
        page::plan_pages(&brother, &three, &job("{}", true), &few).err(),
        Some(PageError::BatchPageCount)
    );
    assert!(page::plan_pages(&brother, &three[..2], &job("{}", true), &few).is_ok());

    let m03 = capabilities::by_id("m03").unwrap();
    assert_eq!(
        plan(&m03, std::slice::from_ref(&label), "{}").err(),
        Some(PageError::BatchUnsupported)
    );

    // Another width, dpi or media mode than the first page's; another
    // height is a batch of two labels.
    let wider = blank(
        696,
        271,
        300,
        MediaSpec {
            width_um: 62_001,
            ..DIE_CUT
        },
    );
    let other_dpi = blank(696, 271, 203, DIE_CUT);
    let roll = blank(696, 1181, 300, ROLL);
    for other in [wider, other_dpi, roll.clone()] {
        assert_eq!(
            plan(&brother, &[label.clone(), other], "{}").err(),
            Some(PageError::MixedBatch)
        );
    }
    let taller = blank(
        696,
        1181,
        300,
        MediaSpec {
            height_um: 100_000,
            ..DIE_CUT
        },
    );
    assert!(plan(&brother, &[label.clone(), taller], "{}").is_ok());

    // Every page of a continuous batch is length-checked, not only the
    // first.
    let short = blank(
        696,
        118,
        300,
        MediaSpec {
            height_um: 10_000,
            ..ROLL
        },
    );
    assert_eq!(
        plan(&brother, &[roll.clone(), short], "{}").err(),
        Some(PageError::ContinuousLength)
    );

    // 255 labels at most, copies included.
    assert!(
        plan(
            &brother,
            &[label.clone(), label.clone()],
            r#"{"copies":127}"#
        )
        .is_ok()
    );
    assert_eq!(
        plan(
            &brother,
            &[label.clone(), label.clone()],
            r#"{"copies":128}"#
        )
        .err(),
        Some(PageError::BatchLabelCount)
    );
    assert_eq!(
        plan(&brother, std::slice::from_ref(&label), r#"{"copies":0}"#).err(),
        Some(PageError::BatchLabelCount)
    );

    // Without batch, a job is one page.
    assert_eq!(
        page::plan_pages(
            &brother,
            &[label.clone(), label],
            &job("{}", false),
            &export_limits()
        )
        .err(),
        Some(PageError::SinglePageCount)
    );
}

#[test]
fn the_page_errors_read_as_the_print_exports_read_today() {
    for (error, text) in [
        (
            PageError::BatchPageCount,
            "batch document count exceeds processing limit",
        ),
        (
            PageError::BatchUnsupported,
            "printer protocol does not support native variable-raster batches",
        ),
        (
            PageError::MixedBatch,
            "batch documents must use the same roll width, DPI, and media mode",
        ),
        (
            PageError::BatchLabelCount,
            "batch label count exceeds cut-every range",
        ),
        (
            PageError::ContinuousMediaUnsupported,
            "printer does not support qualified continuous-media jobs",
        ),
        (
            PageError::ContinuousLength,
            "continuous document length is outside the printer capability range",
        ),
        (
            PageError::ContinuousOptionsWithoutContinuousMedia,
            "continuous print options require continuous media",
        ),
        (
            PageError::CutModeUnsupported,
            "requested continuous cut mode is unsupported by this printer",
        ),
        (
            PageError::ChainedRasterUnsupported,
            "printer does not support chained continuous rasters",
        ),
        (
            PageError::ExtraFeedOutOfRange,
            "continuous extra feed is outside the printer capability range",
        ),
        (
            PageError::CutEveryRange,
            "copy count exceeds cut-every range",
        ),
        (
            PageError::TsplMediaRange,
            "TSPL media dimension is outside range",
        ),
        (
            PageError::BrotherMediaRange,
            "Brother media dimension is outside range",
        ),
        (
            PageError::Plan(protocol::PlanError::Unsupported(
                "LZO compression is not qualified for bundled printers",
            )),
            "protocol does not support this operation: LZO compression is not qualified for bundled printers",
        ),
    ] {
        assert_eq!(error.to_string(), text);
    }
}

#[test]
fn job_options_read_the_options_json_of_the_print_exports_and_batch() {
    let job = JobOptions::from_json(
        r#"{"copies":2,"density":8,"continuous":{"cutMode":"after-job","extraFeedBeforeUm":0,"extraFeedAfterUm":3000,"chainCopies":true},"batch":true}"#,
    )
    .unwrap();
    assert_eq!((job.options.copies, job.options.density), (2, 8));
    assert_eq!(
        job.continuous,
        Some(ContinuousJobOptions {
            cut_mode: capabilities::ContinuousCutMode::AfterJob,
            extra_feed_before_um: 0,
            extra_feed_after_um: 3_000,
            chain_copies: true,
        })
    );
    assert!(job.batch);
    assert!(!JobOptions::from_json("{}").unwrap().batch);

    // `continuous` as a boolean is the protocol option, not a continuous job.
    let job = JobOptions::from_json(r#"{"continuous":true}"#).unwrap();
    assert!(job.options.continuous);
    assert_eq!(job.continuous, None);

    // Unknown fields and wrong types are refused, in the options and in the
    // continuous job, with the texts the print exports gave.
    for (text, error) in [
        (
            r#"{"copies":1,"retry":true}"#,
            serde_json::json!({"copies":1,"retry":true}),
        ),
        (r#"{"copies":"2"}"#, serde_json::json!({"copies":"2"})),
    ] {
        assert_eq!(
            JobOptions::from_json(text).unwrap_err().to_string(),
            serde_json::from_value::<protocol::Options>(error)
                .unwrap_err()
                .to_string()
        );
    }
    let error = JobOptions::from_json(
        r#"{"continuous":{"cutMode":"none","extraFeedBeforeUm":0,"extraFeedAfterUm":0,"chainCopies":false,"retry":1}}"#,
    )
    .unwrap_err()
    .to_string();
    assert!(error.starts_with("unknown field `retry`"), "{error}");
    assert!(
        JobOptions::from_json(r#"{"continuous":{"cutMode":"none"}}"#)
            .unwrap_err()
            .to_string()
            .starts_with("missing field")
    );
    assert!(JobOptions::from_json(r#"{"batch":"yes"}"#).is_err());
    assert_eq!(
        JobOptions::from_json("not json").unwrap_err().to_string(),
        "expected ident at line 1 column 2"
    );
}

#[test]
fn a_continuous_job_is_checked_against_the_page_media_and_the_printer() {
    let brother = capabilities::by_id("ql-1110nwb").unwrap();
    let roll = blank(696, 1181, 300, ROLL);
    let label = blank(696, 271, 300, DIE_CUT);
    let continuous = |cut_mode: &str, chain: bool, before: i64| {
        format!(
            r#"{{"copies":3,"continuous":{{"cutMode":"{cut_mode}","extraFeedBeforeUm":{before},"extraFeedAfterUm":0,"chainCopies":{chain}}}}}"#
        )
    };
    let plan = |page: &page::Page, options: &str| {
        page::plan_pages(
            &brother,
            std::slice::from_ref(page),
            &job(options, false),
            &export_limits(),
        )
    };
    let cut_every = |plan: &protocol::Plan| {
        plan.actions.iter().find_map(|action| match action {
            protocol::Action::CommandWrite { name, bytes, .. } if name == "ESC i A cut every" => {
                Some(bytes[3])
            }
            _ => None,
        })
    };
    assert_eq!(
        cut_every(&plan(&roll, &continuous("after-job", false, 0)).unwrap()),
        Some(3)
    );
    assert_eq!(
        cut_every(&plan(&roll, &continuous("after-each", true, 0)).unwrap()),
        Some(3)
    );
    assert_eq!(
        cut_every(&plan(&roll, &continuous("after-each", false, 0)).unwrap()),
        Some(1)
    );
    assert_eq!(
        plan(&label, &continuous("after-each", false, 0)).err(),
        Some(PageError::ContinuousOptionsWithoutContinuousMedia)
    );
    assert_eq!(
        plan(&roll, &continuous("after-each", false, -1)).err(),
        Some(PageError::ExtraFeedOutOfRange)
    );
    let m03 = capabilities::by_id("m03").unwrap();
    assert_eq!(
        page::plan_pages(
            &m03,
            &[blank(384, 800, 203, ROLL)],
            &job("{}", false),
            &export_limits()
        )
        .err(),
        Some(PageError::ContinuousMediaUnsupported)
    );
}

#[test]
fn a_tspl_job_takes_its_label_size_from_the_page_media() {
    let printer = capabilities::by_id("pm241").unwrap();
    let page = blank(
        320,
        160,
        203,
        MediaSpec {
            width_um: 40_149,
            height_um: 19_950,
            continuous: false,
        },
    );
    let text = |options: &str| {
        let plan = page::plan_pages(
            &printer,
            std::slice::from_ref(&page),
            &job(options, false),
            &export_limits(),
        )
        .unwrap();
        plan.actions
            .iter()
            .find_map(|action| match action {
                protocol::Action::CommandWrite { bytes, .. } if bytes.starts_with(b"SIZE ") => {
                    Some(String::from_utf8(bytes.clone()).unwrap())
                }
                _ => None,
            })
            .unwrap()
    };
    // In tenths of a millimetre, rounded half up: 401 and 200.
    assert!(text("{}").starts_with("SIZE 40.1 mm, 20 mm"));
    let given = text(r#"{"labelWidthTenthsMm":500,"labelHeightTenthsMm":300}"#);
    assert!(given.starts_with("SIZE 50 mm, 30 mm"), "{given}");
}

/// The modules that move out of this crate with the document code.
const DOCUMENT_MODULES: [&str; 11] = [
    "document",
    "template",
    "materialize",
    "render",
    "export",
    "resources",
    "sheet",
    "laposte",
    "pdf_import",
    "importer",
    "schema_types_generated",
];

#[test]
fn page_rs_imports_no_document_module() {
    let source = include_str!("../src/page.rs");
    for module in DOCUMENT_MODULES {
        for path in [format!("crate::{module}"), format!("super::{module}")] {
            assert!(!source.contains(&path), "page.rs names {path}");
        }
    }
    // Every name of every `use crate::` statement, nested groups included.
    let mut rest = source;
    while let Some(start) = rest.find("use crate::") {
        let statement = &rest[start..];
        let end = statement.find(';').expect("a use statement ends");
        for name in statement[..end].split(|c: char| !(c.is_alphanumeric() || c == '_')) {
            assert!(!DOCUMENT_MODULES.contains(&name), "page.rs imports {name}");
        }
        rest = &statement[end..];
    }
}
