//! Lookups on the IR: span -> node, port inference.

use crate::{MotorDevice, Ports, SensorDevice};
use ev3_ir::visit::{expr_children, stmt_exprs, walk_expr, walk_stmts};
use ev3_ir::*;

/// Innermost node (smallest span; the deeper one on ties) whose span contains `span`.
pub fn node_at_span(p: &Program, span: Span) -> Option<BlockId> {
    if span.line == 0 {
        // no text location (e.g. a diagnostic of a program built from blocks)
        return None;
    }
    let mut best: Option<(u32, BlockId)> = None;
    let mut consider = |id: BlockId, s: Span| {
        if s.line == 0 && s.start == 0 && s.end == 0 {
            return;
        }
        if s.start <= span.start && span.end <= s.end {
            let size = s.end - s.start;
            if best.is_none_or(|(b, _)| size <= b) {
                best = Some((size, id));
            }
        }
    };
    fn walk_e(e: &Expr, f: &mut dyn FnMut(BlockId, Span)) {
        f(e.id, e.span);
        for c in expr_children(e) {
            walk_e(c, f);
        }
    }
    fn walk_body(body: &[Stmt], f: &mut dyn FnMut(BlockId, Span)) {
        for s in body {
            f(s.id, s.span);
            for e in stmt_exprs(&s.kind) {
                walk_e(e, f);
            }
            for b in visit::child_bodies(&s.kind) {
                walk_body(b, f);
            }
        }
    }
    for v in &p.vars {
        consider(v.id, v.span);
    }
    for fun in &p.functions {
        consider(fun.id, fun.span);
        walk_body(&fun.body, &mut consider);
    }
    for t in &p.threads {
        consider(t.id, t.span);
        walk_body(&t.body, &mut consider);
    }
    best.map(|b| b.1)
}

fn set_sensor(ports: &mut Ports, port: u8, d: SensorDevice) {
    if (1..=4).contains(&port) {
        let slot = &mut ports.sensors[port as usize - 1];
        if *slot == SensorDevice::None {
            *slot = d;
        }
    }
}

fn read_sensor(ports: &mut Ports, r: &SensorRead) {
    match *r {
        SensorRead::Touch(p) => set_sensor(ports, p, SensorDevice::Touch),
        SensorRead::Color(p, _) => set_sensor(ports, p, SensorDevice::Color),
        SensorRead::Ultrasonic(p, _) => set_sensor(ports, p, SensorDevice::Ultrasonic),
        SensorRead::Gyro(p, _) => set_sensor(ports, p, SensorDevice::Gyro),
        SensorRead::InfraredProximity(p) => set_sensor(ports, p, SensorDevice::Infrared),
        _ => {}
    }
}

/// Devices used by the program. Motor commands decide the motor kind and the first use in text
/// order wins (canonical order: blocks, extra threads, main program); move blocks use large
/// motors; a motor that is only read counts as large.
pub fn infer_ports(p: &Program) -> Ports {
    let mut ports = Ports::default();
    let mut read_motors = [false; 4];
    let bodies: Vec<&Vec<Stmt>> = p
        .functions
        .iter()
        .map(|f| &f.body)
        .chain(p.threads.iter().skip(1).map(|t| &t.body))
        .chain(p.threads.first().map(|t| &t.body))
        .collect();
    for body in bodies {
        walk_stmts(body, &mut |s| {
            let mut cmd = |port: MotorPort, d: MotorDevice| {
                let slot = &mut ports.motors[port.index() as usize];
                if *slot == MotorDevice::None {
                    *slot = d;
                }
            };
            match &s.kind {
                StmtKind::Motor(m) => {
                    cmd(m.port, if m.kind == MotorKind::Medium { MotorDevice::Medium } else { MotorDevice::Large })
                }
                StmtKind::Move(m) => {
                    cmd(m.left, MotorDevice::Large);
                    cmd(m.right, MotorDevice::Large);
                }
                StmtKind::GyroReset { port } => set_sensor(&mut ports, *port, SensorDevice::Gyro),
                _ => {}
            }
            for e in stmt_exprs(&s.kind) {
                walk_expr(e, &mut |x| {
                    if let ExprKind::Sensor(r) = &x.kind {
                        read_sensor(&mut ports, r);
                        if let SensorRead::Motor(mp, _) = r {
                            read_motors[mp.index() as usize] = true;
                        }
                    }
                });
            }
        });
    }
    for (i, read) in read_motors.iter().enumerate() {
        if *read && ports.motors[i] == MotorDevice::None {
            ports.motors[i] = MotorDevice::Large;
        }
    }
    ports
}
