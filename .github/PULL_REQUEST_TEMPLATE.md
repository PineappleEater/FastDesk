## Summary

<!-- Briefly describe what this PR changes and why. -->

## Related Issue

<!-- Closes # -->

## Changes

- 

## Verification

- [ ] `cargo test --workspace --exclude fastdesk-render-win` (macOS) or `--exclude fastdesk-render-mac` (Windows) passes
- [ ] `cd apps/mobile/rust-core && cargo test --all-targets` passes (if mobile core was touched)
- [ ] Frontend builds cleanly (`npm run build`) if UI was modified
- [ ] Tested in both Light and Dark appearances (attach screenshots for visual changes)
- [ ] No personal IP addresses, tokens, or local paths introduced
