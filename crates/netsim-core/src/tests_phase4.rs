//! Pruebas de la Fase 4: comprobación de objetivos de las actividades.

use netsim_schema::{DeviceKind, LabCheck, LabDefinition, LabObjective};

use crate::api::Command;
use crate::lab::LabReport;
use crate::{Engine, SimTime};

fn shipped(json: &str) -> Engine {
    let p = netsim_schema::parse_project(json).expect("el ejemplo se carga");
    crate::tests::engine(&p)
}

fn lab(checks: Vec<LabCheck>) -> LabDefinition {
    LabDefinition {
        title: "t".into(),
        instructions: String::new(),
        objectives: checks
            .into_iter()
            .enumerate()
            .map(|(i, check)| LabObjective {
                id: format!("o{i}"),
                description: String::new(),
                points: 10,
                check,
            })
            .collect(),
    }
}

/// (aprobado, código del detalle) de cada objetivo.
fn summary(r: &LabReport) -> Vec<(bool, Option<&'static str>)> {
    r.results
        .iter()
        .map(|x| (x.passed, x.detail.as_ref().map(|d| d.code)))
        .collect()
}

fn s(x: &str) -> String {
    x.to_owned()
}

#[test]
fn acl_nat_lab_objectives_pass_and_fail_as_expected() {
    let mut e = shipped(include_str!("../../../examples/fase3-acl-nat.nlt"));
    e.advance(SimTime::from_secs(3));
    let l = lab(vec![
        LabCheck::DeviceCount {
            kind: DeviceKind::Pc,
            min: 2,
        },
        LabCheck::DeviceCount {
            kind: DeviceKind::Router,
            min: 2,
        },
        LabCheck::Linked {
            a: s("R1"),
            b: s("Server1"),
        },
        LabCheck::Linked {
            a: s("PC1"),
            b: s("Server1"),
        },
        LabCheck::InterfaceIp {
            device: s("r1"),
            port: s("g0/1"),
            address: s("203.0.113.1/24"),
        },
        LabCheck::InterfaceIp {
            device: s("R1"),
            port: s("g0/1"),
            address: s("203.0.113.2/24"),
        },
        LabCheck::Ping {
            from: s("PC1"),
            to: s("203.0.113.10"),
        },
        LabCheck::Web {
            from: s("PC1"),
            url: s("http://203.0.113.10"),
            contains: Some(s("PAT")),
        },
        LabCheck::Web {
            from: s("PC2"),
            url: s("http://203.0.113.10"),
            contains: None,
        },
        LabCheck::Blocked {
            from: s("PC2"),
            to: s("Server1"),
        },
        LabCheck::WebBlocked {
            from: s("PC2"),
            url: s("http://203.0.113.10"),
        },
        LabCheck::WebBlocked {
            from: s("PC1"),
            url: s("http://203.0.113.10"),
        },
        LabCheck::Ping {
            from: s("PC9"),
            to: s("PC1"),
        },
        LabCheck::Route {
            device: s("R1"),
            prefix: s("203.0.113.0/24"),
            code: Some(s("C")),
        },
        LabCheck::Route {
            device: s("R1"),
            prefix: s("10.0.0.0/8"),
            code: None,
        },
    ]);
    e.drain();
    let before = e.tables("r1");
    let r = e.check_lab(&l);
    assert_eq!(
        summary(&r),
        vec![
            (true, None),
            (false, Some("count")),
            (true, None),
            (false, Some("no-link")),
            (true, None),
            (false, Some("wrong-ip")),
            (true, None),
            (true, None),
            (false, Some("http-error")),
            // PC2 sí llega por ping al servidor: la ACL solo bloquea la web.
            (false, Some("replied")),
            (true, None),
            (false, Some("web-opened")),
            (false, Some("no-device")),
            (true, Some("route")),
            (false, Some("no-route")),
        ]
    );
    assert_eq!(
        r.results[8].detail.as_ref().map(|d| d.args.clone()),
        Some(vec![s("prohibited")])
    );
    assert_eq!((r.score, r.total), (70, 150));
    // Las sondas trabajan sobre una copia: la red del alumno no cambia y no sale nada.
    assert_eq!(e.tables("r1"), before);
    assert_eq!(e.drain(), Vec::new());
}

#[test]
fn routing_and_stp_objectives_follow_convergence() {
    let mut e = shipped(include_str!("../../../examples/fase3-ospf.nlt"));
    let l = lab(vec![
        LabCheck::OspfNeighbors {
            device: s("R1"),
            min: 2,
        },
        LabCheck::Route {
            device: s("R2"),
            prefix: s("192.168.2.0/24"),
            code: Some(s("O")),
        },
        LabCheck::Ping {
            from: s("PC1"),
            to: s("PC2"),
        },
    ]);
    // Recién cargado aún no hay adyacencias ni rutas OSPF. (El ping sí puede llegar: la
    // sonda deja correr unos segundos, como un ping de verdad, y OSPF converge en ellos.)
    let r = e.check_lab(&l);
    assert!(!r.results[0].passed && !r.results[1].passed, "{r:?}");
    e.advance(SimTime::from_secs(30));
    let r = e.check_lab(&l);
    assert_eq!((r.score, r.total), (30, 30), "{r:?}");

    let mut stp = shipped(include_str!("../../../examples/fase3-stp.nlt"));
    stp.advance(SimTime::from_secs(5));
    let l = lab(vec![
        LabCheck::StpRoot { device: s("SW1") },
        LabCheck::StpRoot { device: s("SW2") },
        LabCheck::StpRoot { device: s("PC1") },
    ]);
    assert_eq!(
        summary(&stp.check_lab(&l)),
        vec![
            (true, None),
            (false, Some("not-root")),
            (false, Some("no-stp"))
        ]
    );
}

#[test]
fn checking_twice_gives_the_same_report() {
    let mut e = shipped(include_str!("../../../examples/fase3-acl-nat.nlt"));
    e.advance(SimTime::from_secs(3));
    let l = lab(vec![
        LabCheck::Ping {
            from: s("PC1"),
            to: s("203.0.113.10"),
        },
        LabCheck::Web {
            from: s("PC1"),
            url: s("http://203.0.113.10"),
            contains: None,
        },
    ]);
    let a = e.check_lab(&l);
    let b = e.check_lab(&l);
    assert_eq!(a, b);
    assert_eq!(a.score, 20);
    // Cortar el cable al servidor hace fallar los dos objetivos.
    e.apply(Command::RemoveLink { id: s("l4") });
    e.advance(SimTime::from_secs(1));
    assert_eq!(e.check_lab(&l).score, 0);
}

fn lab_of(json: &str) -> LabDefinition {
    netsim_schema::parse_project(json)
        .expect("parsea")
        .lab
        .expect("tiene actividad")
}

/// Las plantillas de laboratorio empiezan sin puntos y su solución (el ejemplo de la Fase 3
/// del que salen) obtiene la nota máxima.
#[test]
fn shipped_labs_start_at_zero_and_their_solutions_score_full() {
    let cases = [
        (
            include_str!("../../../examples/lab-ospf.nlt"),
            include_str!("../../../examples/fase3-ospf.nlt"),
        ),
        (
            include_str!("../../../examples/lab-acl.nlt"),
            include_str!("../../../examples/fase3-acl-nat.nlt"),
        ),
    ];
    for (lab_json, solution) in cases {
        let l = lab_of(lab_json);
        let mut start = shipped(lab_json);
        start.advance(SimTime::from_secs(30));
        let r = start.check_lab(&l);
        assert!(r.score < r.total, "{}: {r:?}", l.title);
        let mut done = shipped(solution);
        done.advance(SimTime::from_secs(30));
        let r = done.check_lab(&l);
        assert_eq!(r.score, r.total, "{}: {r:?}", l.title);
        assert_eq!(r.total, 100);
    }
    let lan = include_str!("../../../examples/lab-lan.nlt");
    let mut e = shipped(lan);
    e.advance(SimTime::from_secs(3));
    let r = e.check_lab(&lab_of(lan));
    assert_eq!((r.score, r.total), (0, 100), "{r:?}");
}
