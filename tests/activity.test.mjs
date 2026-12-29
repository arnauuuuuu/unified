import test from "node:test";
import assert from "node:assert/strict";
import { historyOf, scaleOf, segments, snapshot } from "../ui/activity.js";

const agents = ["claude", "gpt"];

test("Las solicitudes compartidas llegan a sus destinatarios y las acciones a su IA", () => {
  const events = [
    { id: 2, at: 110, lane: "claude", type: "action", kind: "edit" },
    { id: 1, at: 100, type: "request", to: agents },
    { id: 3, at: 120, type: "request", to: ["gpt"] },
    { id: 4, at: 130, lane: "gpt", type: "action", kind: "command" },
  ];
  const { rows, start, last } = historyOf(events, agents);
  assert.equal(start, 100);
  assert.equal(last, 130);
  assert.deepEqual(
    rows.map((row) => row.own.map((e) => e.id)),
    [
      [1, 2],
      [1, 3, 4],
    ],
  );
  const past = snapshot(rows, 110);
  assert.equal(past.last.gpt.id, 1);
  assert.equal(past.last.claude.id, 2);
  assert.deepEqual(past.counts, { read: [], edit: [110], command: [] });
  assert.deepEqual(snapshot(rows, last).counts.command, [130]);
});

test("Al actualizar una acción se cuenta una sola vez", () => {
  const entries = { 7: { id: 7, at: 500, lane: "gpt", type: "action", kind: "read", state: "running" } };
  entries[7] = { ...entries[7], state: "done" };
  const { rows } = historyOf(entries, agents);
  assert.deepEqual(snapshot(rows, 500).counts.read, [500]);
  assert.deepEqual(segments(rows[0].own, 500, 501), []);
});

test("Los eventos simultáneos se ordenan por id y se agrupan sin duplicar métricas", () => {
  const events = Array.from({ length: 4000 }, (_, id) => ({
    id,
    at: Math.floor(id / 2),
    type: "action",
    kind: id % 2 ? "read" : "edit",
    lane: "gpt",
  }));
  const { rows, start, last } = historyOf(events.reverse(), agents);
  const parts = segments(rows[1].own, start, last);
  assert.ok(parts.length <= 81);
  assert.equal(parts[0].at, 0);
  assert.equal(parts.at(-1).until, last);
  assert.equal(snapshot(rows, 1).last.gpt.id, 3);
  assert.equal(snapshot(rows, last).counts.edit.length, 2000);
});

test("Un encargo nuevo todavía no tiene actividad", () => {
  const { rows, start } = historyOf({}, agents);
  assert.equal(start, undefined);
  assert.deepEqual(snapshot(rows, 0).last, {});
});

test("Los días sin actividad no aplastan lo demás en la línea de tiempo", () => {
  const minute = 60000;
  const day = 24 * 60 * minute;
  const at = (start) => Array.from({ length: 10 }, (_, i) => start + i * minute);
  const events = [...at(0), ...at(2 * day)].map((at, id) => ({ id, at, lane: "gpt", type: "action", kind: id % 2 ? "read" : "edit" }));
  const { rows, start, last } = historyOf(events, agents);
  const scale = scaleOf(rows, start, last);
  const last10 = scale.at(last) - scale.at(2 * day);
  assert.ok(last10 / scale.length > 0.4, `los últimos diez minutos ocupan ${last10 / scale.length}`);
  for (const time of [start, 90000, day, 2 * day + 30000, last]) assert.ok(Math.abs(scale.time(scale.at(time)) - time) < 5);
  assert.equal(segments(rows[1].own, start, last, scale.at).length, 20);
});

test("Sin pausas largas, la línea de tiempo va al ritmo del reloj", () => {
  const events = [0, 1000, 5000, 60000].map((at, id) => ({ id, at, lane: "gpt", type: "message" }));
  const { rows, start, last } = historyOf(events, agents);
  const scale = scaleOf(rows, start, last);
  assert.equal(scale.length, 60000);
  assert.equal(scale.at(30000), 30000);
  assert.equal(scale.time(12345), 12345);
});
