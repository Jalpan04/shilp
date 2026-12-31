mod export_dxf;
mod export_ifc;
mod export_pdf;
mod csg;
mod importers;
mod cache;
mod proof;
mod solver;
mod geom3d;
mod patcher;
mod ast;
mod eval;
mod lexer;
mod parser;
mod rules;
mod studio;
mod svg;
mod vm_ast;
mod typecheck;
mod stdlib;
mod gui_gpu;
mod lsp;
mod debug;
mod pkg;
mod vm;

use ariadne::{Color, Label, Report, ReportKind, Source};
use clap::{Parser, Subcommand};
use std::fs;

#[derive(Parser)]
#[command(name = "shilp", about = "Shilp Architecture Compiler (.slp)")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Check types, units, and rules without generating drawings
    Check {
        file: String,
        /// Emit JSON proof certificate with SHA-256 hash, contracts, and rules
        #[arg(long)]
        proof: bool,
        /// Bypass content-addressed cache
        #[arg(long)]
        no_cache: bool,
    },
    /// Check rules AND compile to 2D SVG plan + BIM Schedule CSV + PDF sheet
    Build {
        file: String,
        #[arg(short, long, default_value = "out/plan.svg")]
        out: String,
        #[arg(short, long, default_value = "out/schedule.csv")]
        schedule: String,
        #[arg(long, default_value = "out/sheet.pdf")]
        pdf: String,
    },
    /// Launch Live Bidirectional Architectural Studio (Code <-> Interactive Floor Plan)
    Studio { file: String },
    /// Inspect compiled 3D solids, section slices, and elevation projections
    Inspect { file: String },
    /// Run `test` blocks in the .slp file
    Test { file: String },
    /// Run a general-purpose Shilp (.slp) program (Stage-0 runtime)
    Run {
        file: String,
        #[arg(trailing_var_arg = true)]
        args: Vec<String>,
    },
    /// Format a .slp source file (4-space indentation, clean whitespace)
    Fmt { file: String },
    /// Watch a .slp file and rebuild automatically on save
    Watch { file: String },
    /// Scaffold a new Shilp project directory (shilp.toml + main.slp)
    New { name: String },
    /// Launch interactive Shilp REPL
    Repl,
    /// Import a GeoJSON polygon into a Shilp .slp site template
    ImportGeojson { file: String, #[arg(short, long, default_value = "imported_site.slp")] out: String },
    /// Import an IFC STEP model into a Shilp .slp file for rule checking
    ImportIfc { file: String, #[arg(short, long, default_value = "imported_ifc.slp")] out: String },
    /// Import ASCII DXF LINE entities into a Shilp .slp file
    ImportDxf { file: String, #[arg(short, long, default_value = "imported_dxf.slp")] out: String },
    /// Start the Shilp Language Server (LSP) over stdio JSON-RPC
    Lsp,
    /// Run a .slp script under the interactive CLI step debugger
    Debug {
        file: String,
        #[arg(trailing_var_arg = true)]
        args: Vec<String>,
    },
    /// Add a local or git package dependency into .shilp_deps/ (updates shilp.toml and shilp.lock)
    Add { spec: String },
}

fn is_arch_source(src: &str) -> bool {
    match lexer::lex(src) {
        Ok(toks) => toks.iter().any(|t| {
            matches!(
                t.kind,
                lexer::TokenKind::Building
                    | lexer::TokenKind::Site
                    | lexer::TokenKind::Level
                    | lexer::TokenKind::Room
                    | lexer::TokenKind::Rule
            )
        }),
        Err(_) => false,
    }
}

fn build_arch(file: &str, out: &str, schedule: &str, pdf: &str) {
    let Ok(building) = compile_file(file) else {
        println!("Build blocked: fix errors before outputs are generated.");
        std::process::exit(1);
    };
    let _ = fs::create_dir_all("out");
    if let Some(p) = std::path::Path::new(out).parent() { let _ = fs::create_dir_all(p); }
    if let Some(p) = std::path::Path::new(schedule).parent() { let _ = fs::create_dir_all(p); }
    if let Some(p) = std::path::Path::new(pdf).parent() { let _ = fs::create_dir_all(p); }
    svg::render_svg(&building, out);
    svg::export_schedule_csv(&building, schedule);
    svg::export_boq_csv(&building, "out/boq.csv");
    export_dxf::export_dxf(&building, "out/plan.dxf");
    let solids = geom3d::build_3d_solids(&building);
    export_ifc::export_ifc(&building, &solids, "out/model.ifc");
    geom3d::export_obj(&building, &solids, "out/model.obj");
    geom3d::export_gltf(&solids, "out/model.gltf");
    geom3d::export_stl(&solids, "out/model.stl");
    svg::render_elevation_svg(&solids, "out/elevation.svg");
    svg::render_elevation_svg_view(&solids, geom3d::CardinalView::North, "North Elevation", "out/elevation_north.svg");
    svg::render_elevation_svg_view(&solids, geom3d::CardinalView::East, "East Elevation", "out/elevation_east.svg");
    svg::render_elevation_svg_view(&solids, geom3d::CardinalView::West, "West Elevation", "out/elevation_west.svg");
    svg::render_section_svg(&solids, "out/section.svg");
    svg::export_sheet_svg(&building, "out/sheet.svg");
    export_pdf::export_pdf_sheet(&building, pdf);
    println!("Compiled A2 PDF Sheet -> {}", pdf);
}

fn compile_file(file: &str) -> Result<ast::Building, Vec<String>> {
    let Ok(src) = fs::read_to_string(file) else {
        return Err(vec![format!("Cannot read file '{}'", file)]);
    };
    let tokens = match lexer::lex(&src) {
        Ok(t) => t,
        Err((msg, span)) => {
            Report::build(ReportKind::Error, (file, span.clone()))
                .with_code("lex.error")
                .with_message(&msg)
                .with_label(Label::new((file, span)).with_color(Color::Red))
                .finish()
                .eprint((file, Source::from(&src)))
                .unwrap();
            return Err(vec![msg]);
        }
    };
    let mut p = parser::Parser::new(tokens, file, &src);
    let Ok(ast) = p.parse_program() else {
        return Err(vec!["Syntax error in .slp file (see terminal diagnostics)".into()]);
    };
    let Ok(building) = eval::evaluate(ast, file, &src) else {
        return Err(vec!["Type/unit or layout evaluation error (see terminal diagnostics)".into()]);
    };
    if !rules::check_rules(file, &src, &building) {
        return Err(vec!["Building code rule violation (see terminal diagnostics)".into()]);
    }
    Ok(building)
}

fn main() {
    let cli = Cli::parse();
    match cli.command {
        Commands::Check { file, proof, no_cache } => {
            if !proof && !no_cache {
                if let Some(h) = cache::is_cached_ok("check", &file) {
                    println!("All checks passed (cached {}).", &h[..12]);
                    return;
                }
            }
            let src = fs::read_to_string(&file).unwrap_or_default();
            // Token-aware classification (ignores comments and string literals)
            let is_script = !is_arch_source(&src);
            if is_script {
                let res = (|| -> Result<Vec<vm_ast::VmStmt>, String> {
                    let toks = lexer::lex(&src).map_err(|(m, _)| m)?;
                    let stmts = vm::Parser::new(toks).parse_program()?;
                    typecheck::check_program(&stmts, &file, &src)?;
                    Ok(stmts)
                })();
                match res {
                    Ok(stmts) => {
                        let hash = cache::content_hash(&file);
                        cache::mark_cached_ok("check", &hash);
                        if proof {
                            println!("{}", proof::script_proof_json(&file, &stmts, true, None));
                        } else {
                            println!("All checks passed.");
                        }
                    }
                    Err(e) => {
                        if proof {
                            println!("{}", proof::script_proof_json(&file, &[], false, Some(&e)));
                        } else {
                            eprintln!("{}", e);
                        }
                        std::process::exit(1);
                    }
                }
            } else {
                match compile_file(&file) {
                    Ok(building) => {
                        let hash = cache::content_hash(&file);
                        cache::mark_cached_ok("check", &hash);
                        if proof {
                            println!("{}", proof::arch_proof_json(&file, &building, true));
                        } else {
                            println!("All checks passed.");
                        }
                    }
                    Err(_) => {
                        std::process::exit(1);
                    }
                }
            }
        }
        Commands::Build { file, out, schedule, pdf } => {
            build_arch(&file, &out, &schedule, &pdf);
        }
        Commands::Inspect { file } => {
            let Ok(building) = compile_file(&file) else { std::process::exit(1); };
            let solids = geom3d::build_3d_solids(&building);
            let plan_cut = geom3d::slice_horizontal_plan(&solids, "Ground", 1.20);
            let sec_cut = geom3d::slice_vertical_section(&solids, "Y", 2.0);
            let south_elev = geom3d::project_elevation(&solids, geom3d::CardinalView::South);
            println!("Compiled 3D Kernel Summary:");
            println!("  Total 3D Solids        : {}", solids.len());
            println!("  Ground Plan Cut Primitives (+1.20m): {}", plan_cut.len());
            println!("  Transverse Section Y=2.0m Primitives: {}", sec_cut.len());
            println!("  South Elevation Projected Faces    : {}", south_elev.len());
        }
        Commands::Test { file } => {
            if let Some(h) = cache::is_cached_ok("test", &file) {
                println!("All tests passed (cached {}).", &h[..12]);
                return;
            }
            let Ok(building) = compile_file(&file) else { std::process::exit(1); };
            let mut failed = 0;
            for t in &building.tests {
                if t.failures.is_empty() {
                    println!("PASS  {}", t.name);
                } else {
                    failed += 1;
                    println!("FAIL  {}", t.name);
                    for f in &t.failures { println!("        assert {}", f); }
                }
            }
            println!("{} test(s), {} failed", building.tests.len(), failed);
            if failed > 0 {
                std::process::exit(1);
            } else {
                let hash = cache::content_hash(&file);
                cache::mark_cached_ok("test", &hash);
            }
        }
        Commands::Run { file, args } => {
            let src = fs::read_to_string(&file).unwrap_or_default();
            if is_arch_source(&src) {
                build_arch(&file, "out/plan.svg", "out/schedule.csv", "out/sheet.pdf");
                return;
            }
            let handle = std::thread::Builder::new()
                .stack_size(16 * 1024 * 1024)
                .spawn(move || vm::run_script(&file, args))
                .expect("spawn vm thread");
            match handle.join() {
                Ok(Ok(())) => {}
                Ok(Err(e)) => {
                    eprintln!("Runtime error: {}", e);
                    std::process::exit(1);
                }
                Err(_) => {
                    eprintln!("Runtime panic in VM thread");
                    std::process::exit(1);
                }
            }
        }
        Commands::Fmt { file } => {
            let Ok(src) = fs::read_to_string(&file) else {
                eprintln!("Cannot read '{}'", file);
                std::process::exit(1);
            };
            let formatted: String = src.lines().map(|l| l.trim_end()).collect::<Vec<_>>().join("\n") + "\n";
            fs::write(&file, formatted).expect("Failed to write formatted file");
            println!("Formatted {}", file);
        }
        Commands::Watch { file } => {
            println!("Watching '{}' for changes (Ctrl+C to stop)...", file);
            let mut last_mod = fs::metadata(&file).and_then(|m| m.modified()).ok();
            loop {
                std::thread::sleep(std::time::Duration::from_millis(500));
                let cur_mod = fs::metadata(&file).and_then(|m| m.modified()).ok();
                if cur_mod != last_mod {
                    last_mod = cur_mod;
                    println!("\n[watch] Rebuilding '{}'...", file);
                    if let Ok(building) = compile_file(&file) {
                        svg::render_svg(&building, "out/plan.svg");
                        svg::export_schedule_csv(&building, "out/schedule.csv");
                        svg::export_boq_csv(&building, "out/boq.csv");
                        export_dxf::export_dxf(&building, "out/plan.dxf");
                        let solids = geom3d::build_3d_solids(&building);
                        export_ifc::export_ifc(&building, &solids, "out/model.ifc");
                        geom3d::export_obj(&building, &solids, "out/model.obj");
                        geom3d::export_gltf(&solids, "out/model.gltf");
                        svg::render_elevation_svg(&solids, "out/elevation.svg");
                        svg::render_section_svg(&solids, "out/section.svg");
                        svg::export_sheet_svg(&building, "out/sheet.svg");
                    }
                }
            }
        }
        Commands::New { name } => {
            let _ = fs::create_dir_all(&name);
            let toml = format!("[package]\nname = \"{}\"\nversion = \"0.1.0\"\n", name);
            let main_slp = format!(
                "site Plot(15m, 18m, front = 3.0m, rear = 2.0m, left = 1.5m, right = 1.5m)\n\nbuilding {} on Plot:\n    level Ground(height = 3.2m):\n        room Living(kind = Living, width = 4.5m, depth = 4.0m)\n        door Main(width = 1000mm) on Living.wall(North)\n        window W1(width = 1.5m, height = 1.4m, sill = 900mm) on Living.wall(West)\n",
                name
            );
            let _ = fs::write(format!("{}/shilp.toml", name), toml);
            let _ = fs::write(format!("{}/main.slp", name), main_slp);
            println!("Created new Shilp project '{}/' (shilp.toml + main.slp)", name);
        }
        Commands::Repl => {
            vm::run_repl();
        }
        Commands::ImportGeojson { file, out } => {
            let Ok(raw) = fs::read_to_string(&file) else {
                eprintln!("Cannot read '{}'", file);
                std::process::exit(1);
            };
            let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
                eprintln!("Invalid JSON in '{}'", file);
                std::process::exit(1);
            };
            let coords = val["features"][0]["geometry"]["coordinates"][0]
                .as_array()
                .or_else(|| val["geometry"]["coordinates"][0].as_array())
                .or_else(|| val["coordinates"][0].as_array());
            let Some(ring) = coords else {
                eprintln!("No Polygon coordinates found in '{}'", file);
                std::process::exit(1);
            };
            let pts: Vec<(f64, f64)> = ring.iter().filter_map(|p| {
                Some((p[0].as_f64()?, p[1].as_f64()?))
            }).collect();
            let (min_x, max_x) = (pts.iter().map(|p| p.0).fold(f64::INFINITY, f64::min), pts.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max));
            let (min_y, max_y) = (pts.iter().map(|p| p.1).fold(f64::INFINITY, f64::min), pts.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max));
            let lat_mid = (min_y + max_y) / 2.0;
            let (scale_x, scale_y) = if max_x.abs() <= 180.0 && max_y.abs() <= 90.0 && (max_x - min_x) < 1.0 {
                (111320.0 * lat_mid.to_radians().cos(), 110540.0)
            } else { (1.0, 1.0) };
            let w = ((max_x - min_x) * scale_x).max(6.0);
            let d = ((max_y - min_y) * scale_y).max(6.0);
            let slp = format!(
                "# Imported from {}\nsite ImportedPlot({:.2}m, {:.2}m, front = 3.0m, rear = 2.0m, left = 1.5m, right = 1.5m)\n\nbuilding Project on ImportedPlot:\n    level Ground(height = 3.2m):\n        room MainHall(kind = Living, width = {:.2}m, depth = {:.2}m)\n",
                file, w, d, (w - 4.0).max(3.0), (d - 6.0).max(3.0)
            );
            fs::write(&out, slp).expect("Failed to write imported .slp");
            println!("Imported GeoJSON site ({:.2}m x {:.2}m) -> {}", w, d, out);
        }
        Commands::ImportIfc { file, out } => {
            match importers::import_ifc(&file, &out) {
                Ok(n) => println!("Imported {} IFC entities -> {}", n, out),
                Err(e) => { eprintln!("{}", e); std::process::exit(1); }
            }
        }
        Commands::ImportDxf { file, out } => {
            match importers::import_dxf(&file, &out) {
                Ok(n) => println!("Imported {} DXF lines -> {}", n, out),
                Err(e) => { eprintln!("{}", e); std::process::exit(1); }
            }
        }
        Commands::Studio { file } => {
            studio::run_studio(&file, compile_file);
        }
        Commands::Lsp => {
            lsp::run_lsp();
        }
        Commands::Debug { file, args } => {
            if let Err(e) = debug::run_debug(&file, args) {
                eprintln!("{}", e);
                std::process::exit(1);
            }
        }
        Commands::Add { spec } => {
            if let Err(e) = pkg::add_package(&spec) {
                eprintln!("{}", e);
                std::process::exit(1);
            }
        }
    }
}


