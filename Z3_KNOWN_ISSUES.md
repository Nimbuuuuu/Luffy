# LUFFY Z3 — Known Issues

1. **Live Reference Console Captures**: No physical Xbox Series S / Series X HDMI capture stream is connected in this environment; pixel-level SSIM/PSNR parity against genuine console frames remains to be measured by playtesters.
2. **Untested GPU Generations**: Only NVIDIA GeForce RTX 5060 Laptop GPU (`Driver 32.0.16.2101`) is physically present for `luffy-gpu-check.exe`; RTX 20/30/40 series cards are untested on this machine.
3. **Offline Updater Manifest**: `check_update` and `verify_installation` work against `CHECKSUMS.sha256` and live GitHub Releases / custom HTTPS `luffy-manifest.json`; binary delta patching falls back to full verified archive/file retrieval until a delta server manifest is hosted.
4. **65 Raw Engine Settings**: Settings under `Advanced -> Experimental graphics` map directly to `settings.ini` title fields; host effect depends on guest title support.
