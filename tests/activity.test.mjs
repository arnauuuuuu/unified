import test from "node:test";
import assert from "node:assert/strict";
import { historyOf, segments, snapshot } from "../ui/activity.js";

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
