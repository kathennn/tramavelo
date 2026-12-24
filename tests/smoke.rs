use std::path::Path;
use tramavelo::{render, Asset};
const FIXTURE: &str = "tests/fixtures/triangle.glb";
#[test]
fn bind_and_half_time_are_distinct_and_use_linear_skinning() {
    let a = Asset::read(Path::new(FIXTURE)).unwrap();
    let p = a.pose(None, 0.0).unwrap();
    let q = a.pose(Some(0), 0.5).unwrap();
    let z = a.pose(Some(0), 1.0).unwrap();
    let pos = |scene: &tramavelo::Pose| scene.instances[0].primitives[0].vertices[0].position.x;
    assert!((pos(&p) + 0.5).abs() < 1e-5);
    assert!((pos(&q) + 0.3).abs() < 1e-5);
    assert!((pos(&z) + 0.1).abs() < 1e-5);
    assert_eq!(q.cameras[0].0, "TestCamera");
}
#[test]
fn genuine_skinned_motion_reaches_pixels() {
    let a = Asset::read(Path::new(FIXTURE)).unwrap();
    let p = a.pose(None, 0.0).unwrap();
    let q = a.pose(Some(0), 1.0).unwrap();
    let im = render::frame(&a, &p, &[], 128, 128, 0, 1.0).unwrap();
    let jm = render::frame(&a, &q, &[], 128, 128, 0, 1.0).unwrap();
    assert_eq!(im.len(), 128 * 128 * 3);
    assert_ne!(im, jm);
    let centroid = |b: &[u8]| {
        let mut s = 0;
        let mut n = 0;
        for (i, p) in b.chunks_exact(3).enumerate() {
            if p[1] > p[0] + 25 {
                s += i % 128;
                n += 1;
            }
        }
        assert!(n > 100);
        s as f32 / n as f32
    };
    assert!(centroid(&jm) - centroid(&im) > 10.);
}
#[test]
fn invalid_animation_selection_and_time_return_errors() {
    let a = Asset::read(Path::new(FIXTURE)).unwrap();
    assert!(a.pose(Some(1), 0.0).is_err());
    assert!(a.pose(Some(0), f32::NAN).is_err());
}
