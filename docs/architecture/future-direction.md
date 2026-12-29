# Future direction

The next milestones are in the [migration plan](../brainstorm/01-gpui-migration.md).

## Boundary rules

1. **Domain is pure.** `snapforge-domain` has only types. No `std::fs`, no `objc`, no ffmpeg, no UI.
2. **Use cases live in `snapforge-core`.** The app asks for a screenshot or a recording; it does not drive the encoder itself.
3. **Platform code stays behind the crates** where it can, so the app is the same on each system.
4. **`packaging/`** is top level. Distribution isn't an app concern.

## Known debt

- **App is not notarized.** Users see a Gatekeeper warning on first launch. Needs an Apple Developer ID and a `notarytool` step in `packaging/macos/`.

## What NOT to do

- Don't split `crates/` further until the pain is real.
- Don't introduce plugin systems, dynamic loading or microservices: wrong layer for a desktop recorder.
- Don't make folders like `common/`, `util/`, `lib/`: vague buckets become dumping grounds.
- Don't change `--identifier com.snapforge.app` in code signing: TCC grants are pinned to it.
