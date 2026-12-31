use crate::ast::Building;
use crate::geom3d::Solid3D;
use std::fmt::Write;
use std::fs;

fn make_guid(seed: usize) -> String {
    format!("2O26ShilpBIM{:010X}", seed)
}

/// Exports compiled 3D solids to an ISO 16739-1 IFC STEP file that opens natively in ArchiCAD / Revit.
pub fn export_ifc(building: &Building, solids: &[Solid3D], out_path: &str) {
    let mut step = String::new();
    let _ = writeln!(step, "ISO-10303-21;");
    let _ = writeln!(step, "HEADER;");
    let _ = writeln!(step, "FILE_DESCRIPTION(('ViewDefinition [CoordinationView_V2.0]'),'2;1');");
    let _ = writeln!(step, "FILE_NAME('{}','2026-12-04T12:00:00',('Architect'),('Shilp'),'Shilp Compiler 0.1','Shilp','');", out_path);
    let _ = writeln!(step, "FILE_SCHEMA(('IFC4'));");
    let _ = writeln!(step, "ENDSEC;");
    let _ = writeln!(step, "DATA;");

    // Core Spatial Hierarchy
    let _ = writeln!(step, "#1=IFCPROJECT('{}',$,'{} Project',$,$,$,$,(#10),#20);", make_guid(1), building.name);
    let _ = writeln!(step, "#2=IFCSITE('{}',$,'Site',$,$,#11,$,$,.ELEMENT.,$,$,$,$,$);", make_guid(2));
    let _ = writeln!(step, "#3=IFCBUILDING('{}',$,'{}',$,$,#11,$,$,.ELEMENT.,$,$,$);", make_guid(3), building.name);
    let _ = writeln!(step, "#4=IFCRELAGGREGATES('{}',$,$,$,#1,(#2));", make_guid(4));
    let _ = writeln!(step, "#5=IFCRELAGGREGATES('{}',$,$,$,#2,(#3));", make_guid(5));

    // Geometry Context & SI Units (Meters)
    let _ = writeln!(step, "#10=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-05,#11,$);");
    let _ = writeln!(step, "#11=IFCAXIS2PLACEMENT3D(#12,$,$);");
    let _ = writeln!(step, "#12=IFCCARTESIANPOINT((0.,0.,0.));");
    let _ = writeln!(step, "#13=IFCDIRECTION((0.,0.,1.));");
    let _ = writeln!(step, "#14=IFCDIRECTION((1.,0.,0.));");
    let _ = writeln!(step, "#20=IFCUNITASSIGNMENT((#21,#22,#23));");
    let _ = writeln!(step, "#21=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);");
    let _ = writeln!(step, "#22=IFCSIUNIT(*,.AREAUNIT.,$,.SQUARE_METRE.);");
    let _ = writeln!(step, "#23=IFCSIUNIT(*,.VOLUMEUNIT.,$,.CUBIC_METRE.);");
    let _ = writeln!(step, "#30=IFCMATERIAL('BrickMasonry',$,'Masonry');");
    let _ = writeln!(step, "#31=IFCMATERIAL('RCC_Concrete',$,'Concrete');");
    let _ = writeln!(step, "#32=IFCPROPERTYSINGLEVALUE('LoadBearing',$,IFCBOOLEAN(.T.),$);");
    let _ = writeln!(step, "#33=IFCPROPERTYSINGLEVALUE('IsExternal',$,IFCBOOLEAN(.T.),$);");
    let _ = writeln!(step, "#34=IFCPROPERTYSET('{}',$,'Pset_WallCommon',$,(#32,#33));", make_guid(34));
    let _ = writeln!(step, "#35=IFCMATERIALLAYER(#30,0.23,.U.,'BrickCore',$,$,$);");
    let _ = writeln!(step, "#36=IFCMATERIALLAYERSET((#35),'BrickCavity230',$);");

    let mut next_id = 100;
    let mut storey_ids = Vec::new();

    for (s_idx, lvl) in building.levels.iter().enumerate() {
        let storey_id = next_id;
        next_id += 1;
        storey_ids.push(format!("#{}", storey_id));

        let _ = writeln!(
            step,
            "#{}=IFCBUILDINGSTOREY('{}',$,'{}',$,$,#11,$,$,.ELEMENT.,{:.3});",
            storey_id,
            make_guid(100 + s_idx),
            lvl.name,
            lvl.elevation_m
        );

        let mut contained_ids = Vec::new();
        let mut last_wall_id: Option<usize> = None;

        for (i, s) in solids.iter().filter(|s| s.level == lvl.name).enumerate() {
            let dx = (s.x2 - s.x1).abs().max(0.01);
            let dy = (s.y2 - s.y1).abs().max(0.01);
            let dz = (s.z2 - s.z1).abs().max(0.01);
            let cx = (s.x1 + s.x2) / 2.0;
            let cy = (s.y1 + s.y2) / 2.0;

            let pt_id = next_id;
            let place_id = next_id + 1;
            let rect_id = next_id + 2;
            let extrude_id = next_id + 3;
            let shape_id = next_id + 4;
            let prod_shape_id = next_id + 5;
            let elem_id = next_id + 6;
            next_id += 7;

            let ifc_class = match s.category.as_str() {
                "Wall" => "IFCWALL",
                "Slab" => "IFCSLAB",
                "Column" => "IFCCOLUMN",
                "Window" => "IFCWINDOW",
                "Stair" => "IFCSTAIRFLIGHT",
                _ => "IFCBUILDINGELEMENTPROXY",
            };

            let _ = writeln!(step, "#{}=IFCCARTESIANPOINT(({:.4},{:.4},{:.4}));", pt_id, cx, cy, s.z1);
            let _ = writeln!(step, "#{}=IFCAXIS2PLACEMENT3D(#{},#13,#14);", place_id, pt_id);
            let _ = writeln!(step, "#{}=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,{:.4},{:.4});", rect_id, dx, dy);
            let _ = writeln!(step, "#{}=IFCEXTRUDEDAREASOLID(#{},#11,#13,{:.4});", extrude_id, rect_id, dz);
            let _ = writeln!(step, "#{}=IFCSHAPEREPRESENTATION(#10,'Body','SweptSolid',(#{}));", shape_id, extrude_id);
            let _ = writeln!(step, "#{}=IFCPRODUCTDEFINITIONSHAPE($,$,(#{}));", prod_shape_id, shape_id);

            if ifc_class == "IFCWINDOW" {
                let open_pt_id = next_id;
                let open_place_id = next_id + 1;
                let open_rect_id = next_id + 2;
                let open_ext_id = next_id + 3;
                let open_shape_id = next_id + 4;
                let open_prod_shape_id = next_id + 5;
                let open_id = next_id + 6;
                let fill_id = next_id + 7;
                next_id += 8;
                let _ = writeln!(step, "#{}=IFCCARTESIANPOINT(({:.4},{:.4},{:.4}));", open_pt_id, cx, cy, s.z1);
                let _ = writeln!(step, "#{}=IFCAXIS2PLACEMENT3D(#{},#13,#14);", open_place_id, open_pt_id);
                let _ = writeln!(step, "#{}=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,{:.4},{:.4});", open_rect_id, dx, dy);
                let _ = writeln!(step, "#{}=IFCEXTRUDEDAREASOLID(#{},#11,#13,{:.4});", open_ext_id, open_rect_id, dz);
                let _ = writeln!(step, "#{}=IFCSHAPEREPRESENTATION(#10,'Body','SweptSolid',(#{}));", open_shape_id, open_ext_id);
                let _ = writeln!(step, "#{}=IFCPRODUCTDEFINITIONSHAPE($,$,(#{}));", open_prod_shape_id, open_shape_id);
                let _ = writeln!(
                    step,
                    "#{}=IFCOPENINGELEMENT('{}',$,'Opening_{}',$,$,#{},#{},$);",
                    open_id, make_guid(3000 + s_idx * 500 + i), s.id, open_place_id, open_prod_shape_id
                );
                let _ = writeln!(
                    step,
                    "#{}=IFCWINDOW('{}',$,'{}',$,$,#{},#{},$,{:.4},{:.4},$,$,$);",
                    elem_id,
                    make_guid(1000 + s_idx * 500 + i),
                    s.id,
                    place_id,
                    prod_shape_id,
                    dz,
                    dx.max(dy)
                );
                let _ = writeln!(
                    step,
                    "#{}=IFCRELFILLSELEMENT('{}',$,$,$,#{},#{});",
                    fill_id, make_guid(4000 + s_idx * 500 + i), open_id, elem_id
                );
                if let Some(wid) = last_wall_id {
                    let void_rel_id = next_id;
                    next_id += 1;
                    let _ = writeln!(
                        step,
                        "#{}=IFCRELVOIDSELEMENT('{}',$,$,$,#{},#{});",
                        void_rel_id, make_guid(4500 + s_idx * 500 + i), wid, open_id
                    );
                }
            } else {
                let _ = writeln!(
                    step,
                    "#{}={}('{}',$,'{}',$,$,#{},#{},$,$);",
                    elem_id,
                    ifc_class,
                    make_guid(1000 + s_idx * 500 + i),
                    s.id,
                    place_id,
                    prod_shape_id
                );
                if ifc_class == "IFCWALL" {
                    last_wall_id = Some(elem_id);
                    let pset_rel_id = next_id;
                    let mat_rel_id = next_id + 1;
                    next_id += 2;
                    let _ = writeln!(
                        step,
                        "#{}=IFCRELDEFINESBYPROPERTIES('{}',$,$,$,(#{}),#34);",
                        pset_rel_id, make_guid(5000 + s_idx * 500 + i), elem_id
                    );
                    let _ = writeln!(
                        step,
                        "#{}=IFCRELASSOCIATESMATERIAL('{}',$,$,$,(#{}),#36);",
                        mat_rel_id, make_guid(6000 + s_idx * 500 + i), elem_id
                    );
                }
            }

            contained_ids.push(format!("#{}", elem_id));
        }

        if !contained_ids.is_empty() {
            let rel_id = next_id;
            next_id += 1;
            let _ = writeln!(
                step,
                "#{}=IFCRELCONTAINEDINSPATIALSTRUCTURE('{}',$,$,$,({}),#{});",
                rel_id,
                make_guid(9000 + s_idx),
                contained_ids.join(","),
                storey_id
            );
        }
    }

    if !storey_ids.is_empty() {
        let _ = writeln!(
            step,
            "#{}=IFCRELAGGREGATES('{}',$,$,$,#3,({}));",
            next_id,
            make_guid(9999),
            storey_ids.join(",")
        );
    }

    let _ = writeln!(step, "ENDSEC;");
    let _ = writeln!(step, "END-ISO-10303-21;");

    fs::write(out_path, step).expect("Failed to write IFC file");
    println!("Compiled OpenBIM IFC 4.3 Model ({} solids) -> {}", solids.len(), out_path);
}
