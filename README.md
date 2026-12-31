# Shilp (`.slp`)

Shilp is a programming language, compiler, and computational BIM toolkit written in Rust with a self-hosted C99 bootstrap compiler (`compiler/shilp_c.slp`). It combines dimensional physical-unit checking, spatial constraint solving, executable building-code rules, and multi-format CAD/BIM exports with a statically type-checked general-purpose runtime.

## Key Features

### Architectural & BIM DSL
- **Parametric Building Modeling:** `site`, `grid`, `building`, `level`, `repeat`, `room` (rectangular and arbitrary polygons), `wall` (straight, diagonal, and curved arcs), `door`, `window`, `curtain_wall`, `stair`, `ramp`, `balcony`, `column`, `beam`, `slab`, `void`, `roof`, `dome`, `railing`, and reusable `component` blocks.
- **Physical Units & Dimensional Type Checking:** Native unit literals (`mm`, `cm`, `m`, `ft`, `in`, `m2`, `sqft`, `m3`, `deg`, `kN`, `kNm`, `kg`, `t`, `C`, `K`, `kWh`, `kW`, `INR`, `USD`) with compile-time dimensional arithmetic checks.
- **Executable Building Codes & Solver:** `rule` and `waive` checks (`codes/india/nbc.slp`), Kahn topological layout solver, inequality validation (`min_area`, `max_aspect_ratio`), and envelope auto-packing (`src/solver.rs`).
- **CSG Openings & Multi-Format Exports:**
  - Arc-length curved/diagonal wall opening subtraction (`src/csg.rs` library primitive; ready for DSL syntax wiring)
  - 2D SVG plans, elevations, sections, and sheet layouts
  - Multi-page A2 landscape PDF 1.4 drawing sets — one sheet per level (`src/export_pdf.rs`)
  - OpenBIM IFC 4.3 with `IFCPROPERTYSET`, `IFCMATERIALLAYERSET`, `IFCOPENINGELEMENT`, `IFCRELVOIDSELEMENT`, and `IFCRELFILLSELEMENT` (`src/export_ifc.rs`)
  - CAD DXF (`src/export_dxf.rs`), 3D OBJ/glTF/STL meshes, and CSV schedules/BOQs
- **Importers:** GeoJSON plot boundaries, IFC STEP models with placement/profile parsing (`shilp import-ifc`), and ASCII DXF `LINE` + `LWPOLYLINE` entities (`shilp import-dxf`).
- **Interactive Visualization:** `viewer.html` (2D SVG, Elevation, Section, 3D OBJ orbit view) and `shilp studio`.

### General-Purpose Language & Runtime
- **Static Type Inference & Generics:** Hindley-Milner + dimensional type checker (`src/typecheck.rs`) with `fn name<T>(...)`, `struct`, `trait`, `impl`, closures/lambdas, `Result`/`Option` (`?`), `break`/`continue`, and strict `Json` boxing (`.as_str()`, `.as_num()`, `.as_bool()`).
- **Safety, Contracts & Verification (Blood/Rattle-inspired):**
  - `requires` / `ensures` contracts on `fn`s (typechecked + runtime-enforced in VM and native C99)
  - `needs { Fs, Net, Sql, Ffi, Gpu }` transitive capability/effect tracking (`needs {}` enforces purity)
  - `fails { ErrA, ErrB }` transitive typed failure tracking
  - Static use-after-`ptr_free` and double-free pointer checks
  - `verify "name" for x in start..end [step s]:` bounded sweep verification blocks
  - `@derive(Show, Eq, Json)` on `struct`s (supported in VM and native C99 method syntax)
- **Concurrency:** OS thread tasks (`spawn`, `join`), typed channels (`chan`, `chan_send`, `chan_recv`), and mutexes (`mutex`).
- **Standard Library (`src/stdlib.rs`):** WinHTTP HTTPS, UDP, WebSockets, JSON, bundled SQLite, regex, SHA-256/HMAC/Base64, gzip/zip, PNG/JPEG/WebP imaging, dynamic C/DLL FFI, raw pointer buffers, and imperative `arch_*` builders.
- **Native 2D Canvas & GPU Compute (`src/gui_gpu.rs`):** Win32 2D window/game loop and Direct3D 11 DirectCompute (`cs_5_0`) shader compilation and dispatch.
- **Embeddable Library (`src/lib.rs`):** `check_slp_source(src)` for in-memory checking and future `wasm32` integration.

### Self-Hosted C99 Bootstrap
- `compiler/shilp_c.slp` compiles `.slp` programs to standalone C99 against `runtime/shilp_rt.h` (native HTTP, threads, crypto, FFI, Win32 2D canvas, and DirectCompute require Windows/MSVC), supporting `struct`, `impl`, `@derive`, method syntax (`a.show()`), `requires`/`ensures` with pre-statements, thread-local `try`/`catch` (`setjmp`/`longjmp`), mutex-protected arena allocation, `|>`, and `spawn`/`join`/`chan`/`mutex`. Verified at Stage-0 -> Stage-1 -> Stage-2 fixed point (`fc /b out\shilp1.c out\shilp2.c`).

## CLI Commands

```text
shilp check <file> [--proof] [--no-cache]   Check types/units/rules/contracts; emit JSON proof
shilp build <file> [-o out] [-s csv] [--pdf pdf]
                                            Compile to SVG, OBJ, glTF, STL, DXF, IFC, CSV, and PDF sheet
shilp studio <file>                         Launch Live Bidirectional Architectural Studio
shilp inspect <file>                        Inspect compiled 3D solids, sections, and elevations
shilp test <file>                           Run `test` blocks in a .slp file
shilp run <file> [args...]                  Run a general-purpose .slp program on the Stage-0 VM
shilp lsp                                   Start the Shilp Language Server (stdio JSON-RPC)
shilp debug <file> [args...]                Run a script under the interactive CLI step debugger
shilp add <spec>                            Add a local/git package into .shilp_deps/ (shilp.toml/lock)
shilp fmt <file>                            Format a .slp source file
shilp watch <file>                          Watch a .slp file and rebuild automatically on save
shilp new <name>                            Scaffold a new Shilp project
shilp repl                                  Launch the interactive Shilp REPL
shilp import-geojson <file> [-o out]        Import GeoJSON polygon into .slp site template
shilp import-ifc <file> [-o out]            Import IFC STEP entities into .slp
shilp import-dxf <file> [-o out]            Import ASCII DXF LINE entities into .slp
```

## Building & Running (Windows)

From `d:\Sangath Intenship\Project 3\shilp` inside a Visual Studio 2022 Developer Command Prompt (`VsDevCmd.bat -arch=x64`):

```powershell
# Build & export an architectural example (including A2 PDF sheet)
cargo run -- build examples/house.slp

# Check with JSON proof certificate
cargo run -- check examples/house.slp --proof

# Run targeted test suites
cargo test --offline --test golden_tests --test typecheck_tests --test safety_tests --test systems_tests --test ecosystem_tests

# Self-hosted C99 bootstrap verification
cargo run -- run compiler/shilp_c.slp compiler/shilp_c.slp out/shilp1.c
cl /O2 /I runtime out/shilp1.c /Fe:out/shilp1.exe
.\out\shilp1.exe compiler/shilp_c.slp out/shilp2.c
fc /b out\shilp1.c out\shilp2.c
```

## Repository Layout

- `src/` — Rust compiler, library (`lib.rs`), parser, unit/type/effect checker, CSG kernel, spatial solver, SVG/DXF/IFC/PDF exporters, IFC/DXF importers, proof & cache modules, VM, stdlib, GUI/GPU runtime, LSP, debugger, package manager
- `compiler/` — Self-hosted `.slp` compilers (`shilp.slp`, `shilp_c.slp`)
- `runtime/` — C99 runtime header (`shilp_rt.h`) for native compiled binaries
- `codes/` — Executable building-code rule libraries (`codes/india/nbc.slp`)
- `examples/` — Architectural and general-purpose `.slp` examples
- `editors/vscode-shilp/` — VS Code extension (syntax highlighting + `shilp lsp` client)
- `tests/` — Golden, typecheck, safety, systems, and ecosystem test suites
- `viewer.html` — Standalone 2D/3D browser viewer for generated outputs
