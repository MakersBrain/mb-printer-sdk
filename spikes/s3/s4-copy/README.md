<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
Copied from spike S4 (branch `spike/s4-pdf-backend`, commit `2ad01b0`,
`spikes/s4/{common,with-krilla,with-pdf-writer}`) so spike S3 can measure what
each PDF backend adds inside the real render module. Changes: explicit package
fields instead of the S4 workspace's, rlib only, and no C ABI export.
