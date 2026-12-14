# Portable runtime and models

- Bundle runtime: Node.js. The packager includes the matching upstream license and third-party notices in `Node-LICENSE.txt`.
- Login helper: Playwright Core as pinned in `bun.lock`. The package's license, notice, and third-party notices are retained under `runtime/node_modules/playwright-core`.
- OCR: RustO! engine (MIT) with its pinned PP-OCRv6 Tiny RTen assets. [Model conversion and model card](https://huggingface.co/byrizki/rusto-models/tree/7cde0edc638527d8c1b716ed5bfea73c7233830b/ppocrv6-tiny). [Original PaddleOCR project](https://github.com/PaddlePaddle/PaddleOCR), Apache 2.0. The corresponding Apache 2.0 license is in `PaddleOCR-Apache-2.0.txt`.
- Study-plan text rendering: [html2text](https://github.com/jugglerchris/rust-html2text) (MIT); see `html2text-MIT.txt`.
- No NEU calendar image or login state is included. The OCR smoke test uses our own synthetic calendar typography.
