import { describe, expect, it } from "@effect/vitest";
import { page, when } from "#ui/test/page.ts";
import { scenario, serve } from "#ui/test/replay.ts";
import { Effect } from "effect";
import type { Home } from "@conductor/core/schemas/index";
import { Root } from "#ui/root.tsx";
import { fakeHost } from "#ui/test/fake-pipe.ts";
import { makeStore } from "#ui/store.ts";
import { renderToStaticMarkup } from "react-dom/server";

const ticket =
  "AFhmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmAQEBAQEBAQEBAQEBAQEBAWh0dHBzOi8vci5leGFtcGxlLw";
const host = `58${"66".repeat(31)}`;

const homeWithMilestones = (failure: string | null): Home => ({
  flow: null,
  projects: [
    {
      checkouts: [],
      cloning: "Idle",
      id: "7w85je",
      issues: [],
      milestones: [
        {
          closed: 2,
          description: "",
          due: "2026-11-01",
          open: 0,
          state: "closed",
          title: "1. Tables",
        },
        {
          closed: 1,
          description: "Load the tables.",
          due: "2026-12-01",
          open: 3,
          state: "open",
          title: "2. Loading",
        },
        { closed: 0, description: "", due: null, open: 0, state: "open", title: "3. Sound" },
      ],
      milestones_failure: failure,
      name: "conductor",
      profiles: [],
      provides: [],
      remote: null,
      title: "Conductor",
    },
  ],
  remote: "origin",
  sync: "Synced",
  synced_secs: null,
  unpushed: 0,
});

const shownApp = (failure: string | null = null): Effect.Effect<string, unknown> =>
  Effect.scoped(
    Effect.gen(function* showing() {
      const turn = scenario("a_claude_turn_streams_asks_and_finishes");
      const fake = yield* Effect.tryPromise(fakeHost);
      const welcome = yield* turn.welcome(1);
      yield* serve(fake, {
        feed: turn.feed(1),
        reply: { Welcome: { ...welcome, home: homeWithMilestones(failure) } },
        results: [],
      });
      const store = yield* makeStore(page(`#join=${ticket}`, undefined, fake.pipe).boundary);
      yield* when(store, (shown) => shown.view().hosts.get(host)?.status.state === "Live");
      return renderToStaticMarkup(<Root store={store} />);
    }),
  );

const listOf = (html: string, state: string): string =>
  new RegExp(`<ul class="milestone-list" data-state="${state}">(?<items>.*?)</ul>`, "v").exec(html)
    ?.groups?.["items"] ?? "";

describe("project milestones", () => {
  it.effect("a milestone holding four issues with one done shows one in four", () =>
    Effect.gen(function* verify() {
      const html = yield* shownApp();
      const open = listOf(html, "open");
      expect(open).toContain('<span class="milestone-title">2. Loading</span>');
      expect(open).toContain('<span class="milestone-due">Due 2026-12-01</span>');
      expect(open).toContain('<progress max="4" value="1"></progress>');
      expect(open).toContain('<span class="milestone-count">1 of 4 done</span>');
      expect(open.indexOf("2. Loading")).toBeLessThan(open.indexOf("3. Sound"));
    }),
  );

  it.effect("a closed milestone is drawn apart from the open ones", () =>
    Effect.gen(function* verify() {
      const html = yield* shownApp();
      expect(listOf(html, "open")).not.toContain("1. Tables");
      expect(listOf(html, "closed")).toContain('<span class="milestone-title">1. Tables</span>');
      expect(listOf(html, "closed")).not.toContain("2. Loading");
    }),
  );

  it.effect(
    "a project whose milestone read failed keeps its last milestones and says the read failed",
    () =>
      Effect.gen(function* verify() {
        const html = yield* shownApp("GitHub's milestones: the tracker is unreachable");
        expect(listOf(html, "open")).toContain('<span class="milestone-title">2. Loading</span>');
        expect(html).toContain(
          '<p class="milestones-failure">Couldn&#x27;t read the milestones: GitHub&#x27;s milestones: the tracker is unreachable</p>',
        );
      }),
  );

  it.effect("a project whose milestones read shows no failure", () =>
    Effect.gen(function* verify() {
      const html = yield* shownApp();
      expect(html).not.toContain("milestones-failure");
    }),
  );
});
