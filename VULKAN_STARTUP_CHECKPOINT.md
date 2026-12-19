# Vulkan startup checkpoint (Milestone Z3.5)

- **Git**: `HEAD` before commit `38d94451154d` on branch `devlopment`.
- **Root causes fixed**:
  1. `crates/larp-vk/src/vk/provider.rs` (`PoolBacking`): used private `VirtualAlloc` (non-shareable) and truncated 64-bit pointer to `i32` `RawFd` in `pages_from`; replaced with `CreateFileMappingW(..., PAGE_READWRITE | SEC_RESERVE)` + `MapViewOfFile` and 64-bit `isize` section handle in `PagesFrom`.
  2. `crates/larp-vk/src/win_compat.rs` (`mem::{store, window, close, map_unpublished, unmap, page_back, page_gone, rows, Table::store_generation}`): stubs returned `Unsupported` / `None` / no-ops; implemented real Windows section-backed store, window mapping, alias mapping (`MapViewOfFileEx` + `VirtualAlloc(MEM_COMMIT)`), view tracking, and 4 MiB regression tests.
  3. `crates/larp-hle/src/modules/xmem.rs` + `crates/larp-vk/src/um.rs`: XMem physical page views (`XMemMapPhysicalPages` / `unmap`), pre-`um::load` replay (`replay_xmem_views`), and committed `XMemVirtualAlloc` regions (`xmem_commit_range` / `register_host_region`) were not registered in `larp_vk::um`; also clamped `XMemVirtualAlloc` `address_range` to `SPACE.end - 1` (`128 GiB - 1`) on Vulkan so all buffer views land inside the GPU `Arena`.
  4. `crates/larp-vk-gpu/src/d3d12x/queue.rs` (`published_meets`): added `cpu_meets` volatile read of `MEM_COMMIT` title memory within `SPACE` so CPU-written memory gates (e.g. `0x100000000`) release command lists when no GPU marker writer exists.
  5. `apps/larp/src/run.rs`: gated `copyback::install` off on Vulkan so `larp_vk_gpu::d3d12x::readback` console-linear title RAM readbacks are not aborted by DX12 `larp_gpu::copyback::buffers` checks.
- **Verification**:
  - `larp-vk` `win_compat::mem::tests`: 2 passed, 0 failed (`four_mib_pool_store_window_and_alias_roundtrip`, `rejects_invalid_store_and_unaligned_map`).
  - `larp-vk-gpu` `d3d12x::queue::tests`: 27 passed, 0 failed.
  - `larp-vk-shader` `spirv::tests::translates_all_shader_stages_and_validates` (with `spirv-val.exe`): 1 passed, 0 failed.
  - Vulkan live run (`staged7`, 60s, `LARP_NO_MODS=1`, Series S, 2560x1600): `ALIVE_AFTER_60S`, `first frame presented` (`PresentX frame=1 planes=2 presented=true`), 4,200+ descriptors bound, graphics + compute shader objects compiled and executed, zero `ERROR` lines, zero `VK_ERROR_DEVICE_LOST`.
  - DX12 live regression (`staged7-dx12`, 30s, `LARP_NO_MODS=1`): `ALIVE_AFTER_30S`, `30.0 fps`, `33.3 ms/frame`, `18 draws/frame`, `0` dropped draws.
- **Packaged build**: `dist/Luffy-win64/Luffy.exe`, Build ID `38d94451154d-20261219170005`, Built UTC `2026-12-19T17:28:31Z`, SHA256 `099EF4DCDED5E00EC580BDFE1AC99EF16095F9B94F331DBEC6896DD1F0217CEB`.
