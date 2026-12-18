mod common;

use common::forest;
use hipso_core::paths::Formats;
use hipso_core::tls::volume::{VolumeJob, VolumeParams, run};

#[test]
fn cancelling_leaves_no_files_behind() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::temp_dir().join(format!("hipso_tlsvol_cancel_{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let s = forest::clean();
    let xyz: Vec<[f64; 3]> = s
        .points
        .iter()
        .filter(|p| p.wood && p.tree == 1)
        .map(|p| p.xyz)
        .collect();
    let input = common::write_las("tlsvol_cancel", &xyz)?;
    let job = VolumeJob {
        input,
        output: dir.join("salida.gpkg"),
        params: VolumeParams::default(),
        formats: Formats {
            vector: true,
            csv: true,
        },
        axes: true,
        model_cloud: true,
        stem_classes: true,
        single: true,
    };
    hipso_core::request_cancel();
    let result = run(&job);
    hipso_core::reset_cancel();
    assert!(result.is_err());
    assert_eq!(std::fs::read_dir(&dir)?.count(), 0);
    Ok(())
}
