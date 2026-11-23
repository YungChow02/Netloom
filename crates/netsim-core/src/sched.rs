//! Planificador de eventos discretos.
//!
//! El orden de entrega es total y estable: primero por tiempo, luego por prioridad
//! (menor = antes) y, en empate, por orden de inserción. Así dos ejecuciones con las
//! mismas entradas entregan los eventos exactamente en el mismo orden.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use crate::SimTime;

/// Prioridad dentro de un mismo instante. Las capas bajas se procesan primero
/// (un enlace que cae antes de que se intente transmitir por él).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Priority {
    Physical = 0,
    Link = 1,
    Network = 2,
    Transport = 3,
    Application = 4,
    User = 5,
}

/// Evento entregado por [`Scheduler::pop`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduledEvent<E> {
    pub at: SimTime,
    pub priority: Priority,
    pub seq: u64,
    pub event: E,
}

#[derive(Debug, Clone)]
struct Entry<E> {
    at: SimTime,
    priority: Priority,
    seq: u64,
    event: E,
}

impl<E> Entry<E> {
    fn key(&self) -> (SimTime, Priority, u64) {
        (self.at, self.priority, self.seq)
    }
}

impl<E> PartialEq for Entry<E> {
    fn eq(&self, other: &Self) -> bool {
        self.key() == other.key()
    }
}
impl<E> Eq for Entry<E> {}
impl<E> PartialOrd for Entry<E> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl<E> Ord for Entry<E> {
    /// Invertido: `BinaryHeap` es de máximos y queremos el menor primero.
    fn cmp(&self, other: &Self) -> Ordering {
        other.key().cmp(&self.key())
    }
}

/// Cola de eventos con reloj virtual monótono.
#[derive(Debug, Clone)]
pub struct Scheduler<E> {
    now: SimTime,
    next_seq: u64,
    heap: BinaryHeap<Entry<E>>,
}

impl<E> Default for Scheduler<E> {
    fn default() -> Self {
        Self::new()
    }
}

impl<E> Scheduler<E> {
    pub fn new() -> Self {
        Self {
            now: SimTime::ZERO,
            next_seq: 0,
            heap: BinaryHeap::new(),
        }
    }

    /// Instante actual del reloj virtual.
    pub fn now(&self) -> SimTime {
        self.now
    }

    pub fn len(&self) -> usize {
        self.heap.len()
    }

    pub fn is_empty(&self) -> bool {
        self.heap.is_empty()
    }

    /// Programa un evento en un instante absoluto. Si `at` ya pasó, se entrega en `now`:
    /// el reloj nunca retrocede. Devuelve el número de secuencia asignado.
    pub fn schedule_at(&mut self, at: SimTime, priority: Priority, event: E) -> u64 {
        let seq = self.next_seq;
        self.next_seq += 1;
        self.heap.push(Entry {
            at: at.max(self.now),
            priority,
            seq,
            event,
        });
        seq
    }

    /// Programa un evento dentro de `delay` desde ahora.
    pub fn schedule_in(&mut self, delay: SimTime, priority: Priority, event: E) -> u64 {
        self.schedule_at(self.now + delay, priority, event)
    }

    /// Adelanta el reloj sin procesar eventos (nunca lo atrasa).
    pub fn advance_to(&mut self, t: SimTime) {
        self.now = self.now.max(t);
    }

    /// Instante del próximo evento, si hay alguno.
    pub fn peek_time(&self) -> Option<SimTime> {
        self.heap.peek().map(|e| e.at)
    }

    /// Saca el próximo evento y adelanta el reloj hasta su instante.
    pub fn pop(&mut self) -> Option<ScheduledEvent<E>> {
        let e = self.heap.pop()?;
        self.now = self.now.max(e.at);
        Some(ScheduledEvent {
            at: e.at,
            priority: e.priority,
            seq: e.seq,
            event: e.event,
        })
    }

    /// Entrega en orden todos los eventos con instante `<= until` y deja el reloj en
    /// `until`. `handler` puede programar eventos nuevos, que se respetan si caen dentro
    /// del intervalo. Devuelve cuántos eventos se procesaron.
    pub fn run_until(
        &mut self,
        until: SimTime,
        mut handler: impl FnMut(&mut Self, ScheduledEvent<E>),
    ) -> usize {
        let mut processed = 0;
        while self.peek_time().is_some_and(|t| t <= until) {
            if let Some(ev) = self.pop() {
                handler(self, ev);
                processed += 1;
            }
        }
        self.now = self.now.max(until);
        processed
    }

    /// Vacía la cola sin mover el reloj.
    pub fn clear(&mut self) {
        self.heap.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn drain<E>(s: &mut Scheduler<E>) -> Vec<ScheduledEvent<E>> {
        std::iter::from_fn(|| s.pop()).collect()
    }

    #[test]
    fn delivers_by_time_then_priority_then_insertion() {
        let mut s = Scheduler::new();
        s.schedule_at(SimTime::from_millis(5), Priority::User, "c");
        s.schedule_at(SimTime::from_millis(1), Priority::Network, "b");
        s.schedule_at(SimTime::from_millis(1), Priority::Physical, "a");
        s.schedule_at(SimTime::from_millis(5), Priority::User, "d");
        let order: Vec<_> = drain(&mut s).into_iter().map(|e| e.event).collect();
        assert_eq!(order, ["a", "b", "c", "d"]);
        assert_eq!(s.now(), SimTime::from_millis(5));
    }

    #[test]
    fn past_events_are_clamped_to_now() {
        let mut s = Scheduler::new();
        s.schedule_at(SimTime::from_secs(2), Priority::User, 1);
        s.pop();
        s.schedule_at(SimTime::from_secs(1), Priority::User, 2);
        let e = s.pop().expect("evento");
        assert_eq!(e.at, SimTime::from_secs(2));
        assert_eq!(s.now(), SimTime::from_secs(2));
    }

    #[test]
    fn schedule_in_is_relative_to_now() {
        let mut s = Scheduler::new();
        s.schedule_at(SimTime::from_secs(1), Priority::User, 0);
        s.pop();
        s.schedule_in(SimTime::from_millis(250), Priority::User, 1);
        assert_eq!(s.peek_time(), Some(SimTime::from_nanos(1_250_000_000)));
    }

    #[test]
    fn run_until_handles_cascading_events() {
        let mut s = Scheduler::new();
        s.schedule_at(SimTime::from_millis(1), Priority::Link, 0u32);
        let mut seen = Vec::new();
        let n = s.run_until(SimTime::from_millis(10), |s, ev| {
            seen.push((ev.at.as_millis(), ev.event));
            if ev.event < 20 {
                s.schedule_in(SimTime::from_millis(3), Priority::Link, ev.event + 1);
            }
        });
        // 1, 4, 7, 10 ms entran; 13 ms queda pendiente.
        assert_eq!(seen, vec![(1, 0), (4, 1), (7, 2), (10, 3)]);
        assert_eq!(n, 4);
        assert_eq!(s.now(), SimTime::from_millis(10));
        assert_eq!(s.len(), 1);
    }

    #[test]
    fn run_until_advances_clock_when_idle() {
        let mut s: Scheduler<()> = Scheduler::default();
        assert!(s.is_empty());
        assert_eq!(s.run_until(SimTime::from_secs(3), |_, _| {}), 0);
        assert_eq!(s.now(), SimTime::from_secs(3));
    }

    #[test]
    fn clear_keeps_clock() {
        let mut s = Scheduler::new();
        s.schedule_at(SimTime::from_secs(1), Priority::User, ());
        s.pop();
        s.schedule_in(SimTime::from_secs(1), Priority::User, ());
        s.clear();
        assert!(s.is_empty());
        assert_eq!(s.now(), SimTime::from_secs(1));
    }

    fn priority() -> impl Strategy<Value = Priority> {
        prop_oneof![
            Just(Priority::Physical),
            Just(Priority::Link),
            Just(Priority::Network),
            Just(Priority::Transport),
            Just(Priority::Application),
            Just(Priority::User),
        ]
    }

    proptest! {
        /// La entrega respeta siempre el orden total (tiempo, prioridad, secuencia)
        /// y el reloj nunca retrocede.
        #[test]
        fn delivery_order_is_total_and_monotonic(
            items in proptest::collection::vec((0u64..1_000, priority()), 0..300)
        ) {
            let mut s = Scheduler::new();
            for (i, (t, p)) in items.iter().enumerate() {
                s.schedule_at(SimTime::from_nanos(*t), *p, i);
            }
            let out = drain(&mut s);
            prop_assert_eq!(out.len(), items.len());
            for w in out.windows(2) {
                prop_assert!((w[0].at, w[0].priority, w[0].seq) < (w[1].at, w[1].priority, w[1].seq));
            }
        }

        /// Determinismo: dos planificadores con las mismas entradas producen la misma salida.
        #[test]
        fn identical_inputs_give_identical_outputs(
            items in proptest::collection::vec((0u64..50, priority()), 0..200)
        ) {
            let run = || {
                let mut s = Scheduler::new();
                for (i, (t, p)) in items.iter().enumerate() {
                    s.schedule_at(SimTime::from_nanos(*t), *p, i);
                }
                drain(&mut s).into_iter().map(|e| e.event).collect::<Vec<_>>()
            };
            prop_assert_eq!(run(), run());
        }
    }
}
