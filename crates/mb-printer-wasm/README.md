<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
# @makersbrain/printer-sdk

The Makers' Brain thermal-printer protocol SDK for browsers and Node:
deterministic bindings over `mb-printer-core` and `mb-printer-executor` for the
printer catalogue, media presets, planning rendered pages into protocol
plans, status requests and replies, IPP encoding and decoding, and plan
execution over browser transports.

The package reads no label document. Documents are validated, rendered and
exported by the Studio SDK, `@makersbrain/studio-sdk` from
[mb-studio-sdk](https://github.com/MakersBrain/mb-studio-sdk), whose
`renderMonoPage(documentJson)` returns the page this package plans.

Browser applications use the web export and initialize its WASM module:

```js
import init, { plan, parseStatus, statusPlan } from "@makersbrain/printer-sdk/web";
await init();
const protocolPlan = plan("m110", [page], JSON.stringify({ copies: 1 }));
```

The module exports 12 functions:

| Function | What it does |
| --- | --- |
| `buildInfo()` | JSON identity of the module (below) |
| `printerCapabilities()` | the bundled printer catalogue as JSON |
| `mediaPresets(modelId)` | every media a model can carry |
| `matchMedia(modelId, widthMm, heightMm)` | the preset a printer reported, or `null` |
| `prepare(pages, raster)` | colour, grey and one-bit pages as the packed one-bit pages `plan` takes |
| `plan(modelId, pages, optionsJson)` | the protocol plan of rendered pages, its writes as bytes |
| `protocolPlan(modelId, widthBytes, height, bytesJson)` | the plan of one packed raster, with a fixed 62 x 29 mm Brother media |
| `statusPlan(modelId)` | a plan that only asks the printer for its status, its writes as bytes |
| `parseStatus(modelId, frames)` | the status a printer returned to its `statusPlan` |
| `decodeIpp(bytes, maximumMessageBytes)` | an IPP message as JSON |
| `encodeIpp(messageJson, maximumMessageBytes)` | an IPP message as bytes |
| `executePlan(planJson, transport, timing, signal, onProgress)` | runs a plan over a transport |

`plan(modelId, pages, optionsJson)` takes `MonoPage`s: `kind: "mono"`,
`width`, `height`, `dpi`, the dots packed most significant bit first in a
`Uint8Array` `pixels`, and the `media` each page was rendered for, in
micrometres (`widthUm`, `heightUm`, `continuous`). The options are the strict
camel-case protocol option object, including `copies`, `density`, feed,
speed, offsets, TSPL media dimensions, Brother cut and compression settings
and `continuous` job options, plus `batch` for a Brother native batch of
several pages. Unknown option fields and unsafe zero copy or cut cadence
values are rejected. It returns the plan as an object, `ProtocolPlan`:
`protocol`, `source_commit` and `actions`, each action as the plan JSON names
it, with the `bytes` of each write a `Uint8Array`. `statusPlan` returns a
`StatusPlan` of `actions` and `protocol` the same way. Written with each
`Uint8Array` as an array of numbers, a plan is the plan JSON `executePlan`
takes:

```js
const planJson = JSON.stringify(protocolPlan, (_key, value) =>
  value instanceof Uint8Array ? Array.from(value) : value);
```

`prepare(pages, raster)` takes `PrinterPage`s and returns a `MonoPage` for
each, with the page's `dpi` and `media`, ready for `plan`. A `GreyPage`
(`kind: "grey"`) has one byte a dot, 0 black to 255 white; an `RgbaPage`
(`kind: "rgba"`) four, straight-alpha sRGB as `ImageData` holds them, and
prints as its grey over white paper (`(2126 R + 7152 G + 722 B) / 10000`,
truncated); a `MonoPage` comes back as it is. `raster` is an output
profile's `raster` from the Studio v6 schema: `dither`, one of `"auto"`,
`"threshold"`, `"bayer"`, `"floyd-steinberg"` and `"atkinson"`, and
`threshold`, 0 to 255, which `"threshold"` alone reads; left out, they are
`"auto"` and 128. A grey or colour page may list `regions`, rectangles in
dots that dither with their own `dither` and `threshold`, in order, over the
page's; a region changes no dot outside its rectangle, which is clipped to
the page. One call takes at most 1,000 pages, 128 MiB of pixels, 100
million pixels a page and 10,000 regions, and its regions dither at most the
dots of its grey and colour pages plus those of the largest (twice the page
for a call of one page); more is refused with `prepare.pages_too_large`
before any page is dithered.

```js
const [mono] = prepare([{ kind: "grey", width, height, dpi: 203, pixels, media }], { dither: "atkinson" });
const protocolPlan = plan("m110", [mono], JSON.stringify({ copies: 1 }));
```

`parseStatus(modelId, frames)` decodes the `Uint8Array` status replies of a
`statusPlan`: the model's `protocol`, the status, and for a Brother printer
the matched media preset.

`executePlan` takes the plan JSON or the plan object itself, a `statusPlan`
object included, which executes the same bytes. Pass it the object that
`plan` or `statusPlan` returned, as it is, rather than its JSON: the module
reads the object without JSON text, copying each write's `Uint8Array` once,
so a large plan starts executing at once.

Every fault the module detects, an argument of the wrong type included,
makes the function throw (and `executePlan` reject with) a `PrinterError`,
the safe wire error of the Studio architecture review plan:
a plain object of `version` 1, a dotted `code` such as `printer.unknown_model`
or `plan.continuous_length`, the code's fixed English `message`, and
`details` of indices and a field pointer where they help. It never holds a
value from the request. `fixtures/printer-errors.json` in the repository
lists every code with its message and a request that triggers it.

CommonJS Node applications use the synchronous Node export:

```js
const sdk = require("@makersbrain/printer-sdk/node");
const printers = JSON.parse(sdk.printerCapabilities());
```

`@makersbrain/printer-sdk/adapters` exports thin `WebBluetoothTransport`,
`WebUsbTransport`, and `WebSerialTransport` I/O wrappers. Plan execution is the
Promise-based `executePlan(planJson, transport, timing, signal, onProgress)`
export from the WebAssembly package and uses the same Rust executor as native
clients. Device discovery, permission prompts, opening, and interface claiming
remain application responsibilities. WebUSB exposes independent atomic-command
and physical-raster limits so a bulk endpoint can retain complete commands while
chunking raster data to its qualified packet size. Web Bluetooth requires
write-without-response and treats the notification characteristic as optional.
For a capability whose `flowControl` is `phomemo-credit`, construct
`WebBluetoothTransport` with `"phomemo-credit"` as its fourth argument. The
adapter then consumes limit/credit frames internally and gates every write;
the M110s capability marks its FF03 notification characteristic as required.

`@makersbrain/printer-sdk/hardware-acceptance/*` exports the hardware
acceptance matrix, the report schema and a report template.

Within this repository, editor integration tests may use the stable generated
entrypoint `mb-printer-sdk/crates/mb-printer-wasm/pkg/web/mb_printer_wasm.js`
after running `npm run build` in this package. `npm run build:printers` is
the same build under the name the printers-only build of stories E2-12 to
E2-18 had, for the consumers that still call it.

## Build identity

`buildInfo()` returns JSON describing the embedded module: `name`, `version`,
the full git `commit` it was compiled from, whether the tree was `dirty`, and
the `protocolSourceCommit` stamped into plans. `build.rs` reads the commit from
git; set `MB_SDK_GIT_COMMIT` (and optionally `MB_SDK_GIT_DIRTY=1`) when building
from an archive or container without a repository.

Generated bindings use `wasm-bindgen-cli 0.2.127`. The module is compiled with
the workspace's `wasm-release` profile (LTO, one codegen unit, `opt-level =
"s"`) and then optimised with `wasm-opt -Oz` from binaryen 129, which also
drops its name section. Package metadata records the generator, the optimiser
and the license, and the tarball includes the complete AGPL-3.0-or-later
license text.
