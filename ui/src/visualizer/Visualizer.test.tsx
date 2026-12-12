import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { VisualizerView } from "../generated/VisualizerView";

const api = vi.hoisted(() => ({
  getVisualizerView: vi.fn(),
  onVisualizerView: vi.fn(),
  unlisten: vi.fn(),
}));

vi.mock("../tauriApi", () => ({
  getVisualizerView: api.getVisualizerView,
  onVisualizerView: api.onVisualizerView,
}));

import { Visualizer } from "./Visualizer";

let send: (view: VisualizerView) => void;

async function open(view: VisualizerView = "bubble") {
  api.getVisualizerView.mockResolvedValue(view);
  const rendered = render(<Visualizer />);
  await act(async () => {});
  return rendered;
}

const click = (name: string) => fireEvent.click(screen.getByRole("button", { name }));
const type = (label: string, value: string) =>
  fireEvent.change(screen.getByLabelText(label), { target: { value } });
const key = (name: string, target: Element = document.body) =>
  fireEvent.keyDown(target, { key: name });
const wait = (ms: number) => act(() => vi.advanceTimersByTime(ms));
const stepText = () => screen.getByText(/^Step \d+ of \d+$/).textContent!;
const stepNumber = () => Number(stepText().split(" ")[1]);
const stepTotal = () => Number(stepText().split(" ")[3]);
const sentence = () => document.querySelector('[aria-live="polite"]')!.textContent;
const method = () => screen.getByLabelText("Method") as HTMLSelectElement;
const pressed = (name: string) =>
  screen.getByRole("button", { name }).getAttribute("aria-pressed");
const bars = () => within(screen.getByRole("list", { name: "Numbers being sorted" })).getAllByRole("listitem");
const barValues = () => bars().map((bar) => Number(bar.querySelector(".bar-value")!.textContent));
const nodes = () =>
  Array.from(document.querySelectorAll(".list-chain .node-value"), (n) => Number(n.textContent));

/** Types numbers and submits them. */
function enterNumbers(text: string) {
  type("Numbers", text);
  click("Use these numbers");
}

describe("Visualizer", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    api.unlisten.mockReset();
    api.getVisualizerView.mockReset();
    api.onVisualizerView.mockReset().mockImplementation(async (cb) => {
      send = cb;
      return api.unlisten;
    });
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it("the_saved_view_picks_the_tab_and_method", async () => {
    await open("selection");
    expect(pressed("Sorting")).toBe("true");
    expect(method().value).toBe("selection");
  });

  it("the_saved_view_can_pick_the_linked_list", async () => {
    await open("linkedList");
    expect(pressed("Linked list")).toBe("true");
    expect(screen.queryByLabelText("Method")).toBeNull();
  });

  it("the_event_switches_the_view_and_the_same_view_selects_it_again", async () => {
    await open("bubble");
    act(() => send("linkedList"));
    expect(pressed("Linked list")).toBe("true");
    act(() => send("insertion"));
    expect(method().value).toBe("insertion");
    click("Linked list");
    act(() => send("insertion"));
    expect(pressed("Sorting")).toBe("true");
    expect(method().value).toBe("insertion");
  });

  it("an_event_wins_over_a_saved_view_that_arrives_later", async () => {
    let answer: (view: VisualizerView) => void = () => {};
    api.getVisualizerView.mockReturnValue(new Promise((resolve) => (answer = resolve)));
    render(<Visualizer />);
    await act(async () => {});
    act(() => send("linkedList"));
    await act(async () => answer("selection"));
    expect(pressed("Linked list")).toBe("true");
  });

  it("a_failed_view_request_is_shown", async () => {
    api.getVisualizerView.mockRejectedValue(new Error("not allowed"));
    render(<Visualizer />);
    await act(async () => {});
    expect(screen.getByRole("alert").textContent).toContain("not allowed");
  });

  it("play_advances_to_the_end_and_stops_and_play_again_restarts", async () => {
    await open();
    enterNumbers("3 1 2");
    const total = stepTotal();
    expect(stepNumber()).toBe(1);
    click("Play");
    wait(899);
    expect(stepNumber()).toBe(1);
    wait(1);
    expect(stepNumber()).toBe(2);
    wait(900 * total);
    expect(stepNumber()).toBe(total);
    expect(vi.getTimerCount()).toBe(0);
    click("Play");
    expect(stepNumber()).toBe(1);
    expect(screen.getByRole("button", { name: "Pause" })).toBeTruthy();
  });

  it("speed_changes_the_time_per_step", async () => {
    await open();
    type("Speed", "2");
    click("Play");
    wait(450);
    expect(stepNumber()).toBe(2);
    type("Speed", "0.5");
    wait(1799);
    expect(stepNumber()).toBe(2);
    wait(1);
    expect(stepNumber()).toBe(3);
  });

  it("step_buttons_restart_and_jump_to_end", async () => {
    await open();
    click("Jump to end");
    expect(stepNumber()).toBe(stepTotal());
    click("Step back");
    expect(stepNumber()).toBe(stepTotal() - 1);
    click("Restart");
    expect(stepNumber()).toBe(1);
    click("Step back");
    expect(stepNumber()).toBe(1);
    click("Step forward");
    expect(stepNumber()).toBe(2);
  });

  it("space_toggles_and_arrows_step", async () => {
    await open();
    key("ArrowRight");
    key("ArrowRight");
    expect(stepNumber()).toBe(3);
    key("ArrowLeft");
    expect(stepNumber()).toBe(2);
    key(" ");
    wait(900);
    expect(stepNumber()).toBe(3);
    key(" ");
    wait(5000);
    expect(stepNumber()).toBe(3);
  });

  it("space_on_a_player_button_plays_instead_of_pressing_it", async () => {
    await open();
    const forward = screen.getByRole("button", { name: "Step forward" });
    // false: the default action (pressing the button) was prevented.
    expect(key(" ", forward)).toBe(false);
    expect(screen.getByRole("button", { name: "Pause" })).toBeTruthy();
    expect(key(" ", screen.getByRole("button", { name: "Random" }))).toBe(true);
    expect(screen.getByRole("button", { name: "Pause" })).toBeTruthy();
  });

  it("keys_are_left_alone_while_typing_or_choosing", async () => {
    await open();
    for (const field of [screen.getByLabelText("Numbers"), method()]) {
      expect(key(" ", field)).toBe(true);
      expect(key("ArrowRight", field)).toBe(true);
    }
    expect(stepNumber()).toBe(1);
    expect(screen.getByRole("button", { name: "Play" })).toBeTruthy();
  });

  it.each([
    ["numbers", () => enterNumbers("9 4 6 1")],
    ["method", () => fireEvent.change(method(), { target: { value: "insertion" } })],
    ["tab", () => click("Linked list")],
    ["view event", () => act(() => send("selection"))],
  ])("changing_the_%s_while_playing_stops_at_step_1", async (_, change) => {
    await open();
    click("Play");
    wait(1800);
    expect(stepNumber()).toBe(3);
    change();
    expect(stepNumber()).toBe(1);
    expect(screen.getByRole("button", { name: "Play" })).toBeTruthy();
    wait(5000);
    expect(stepNumber()).toBe(1);
  });

  it("coming_back_to_a_tab_keeps_the_numbers_and_shows_step_1", async () => {
    await open();
    enterNumbers("9 4 6");
    click("Step forward");
    click("Linked list");
    click("Sorting");
    expect(stepNumber()).toBe(1);
    expect(barValues()).toEqual([9, 4, 6]);
  });

  it("bad_numbers_show_an_alert_and_change_nothing", async () => {
    await open();
    enterNumbers("9 4 6");
    click("Step forward");
    enterNumbers("9 x");
    expect(screen.getByRole("alert").textContent).toContain("2 to 20");
    expect(stepNumber()).toBe(2);
    expect(barValues()).toEqual([9, 4, 6]);
    enterNumbers("2 1");
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("random_gives_a_valid_list", async () => {
    await open();
    for (const chance of [0, 0.5, 0.999999]) {
      vi.spyOn(Math, "random").mockReturnValue(chance);
      click("Random");
      const values = barValues();
      expect(values.length).toBeGreaterThanOrEqual(2);
      expect(values.length).toBeLessThanOrEqual(20);
      expect(values.every((v) => Number.isInteger(v) && v >= 0 && v <= 999)).toBe(true);
      expect((screen.getByLabelText("Numbers") as HTMLInputElement).value).toBe(values.join(", "));
    }
  });

  it("the_sentence_is_announced_politely", async () => {
    await open();
    expect(sentence()).toBe("Start with these numbers.");
    click("Step forward");
    expect(sentence()).toMatch(/^Is \d+ bigger than \d+\?/);
  });

  it("marked_bars_carry_a_text_label", async () => {
    await open();
    enterNumbers("5 2");
    click("Step forward");
    expect(bars().map((bar) => bar.textContent)).toEqual(["5Compare", "2Compare"]);
    click("Step forward");
    expect(bars().map((bar) => bar.textContent)).toEqual(["2Swap", "5Swap"]);
    click("Jump to end");
    expect(bars().map((bar) => bar.textContent)).toEqual(["2Sorted", "5Sorted"]);
  });

  it("list_operations_show_their_steps_from_the_start", async () => {
    await open("linkedList");
    const before = nodes();
    type("Value", "42");
    click("Insert front");
    expect(stepNumber()).toBe(1);
    expect(sentence()).toBe("Make a new node with value 42.");
    expect(screen.getByText("Not linked")).toBeTruthy();
    click("Jump to end");
    expect(nodes()).toEqual([42, ...before]);
    type("Position", "1");
    click("Delete at position");
    expect(stepNumber()).toBe(1);
    expect(screen.getByText("Looking here")).toBeTruthy();
    click("Jump to end");
    expect(nodes()).toEqual([42, ...before.slice(1)]);
    type("Value", "7");
    click("Insert end");
    click("Jump to end");
    type("Position", "0");
    click("Insert at position");
    click("Jump to end");
    expect(nodes()).toEqual([7, 42, ...before.slice(1), 7]);
    click("Search");
    expect(stepNumber()).toBe(1);
    click("Jump to end");
    expect(sentence()).toBe("Found 7 at position 0.");
  });

  it("bad_list_input_shows_an_alert_and_changes_nothing", async () => {
    await open("linkedList");
    const before = nodes();
    click("Step forward");
    const said = sentence();
    type("Value", "1000");
    click("Insert front");
    expect(screen.getByRole("alert").textContent).toContain("0 to 999");
    type("Position", "");
    click("Delete at position");
    expect(screen.getByRole("alert").textContent).toContain("position");
    expect(nodes()).toEqual(before);
    expect(sentence()).toBe(said);
  });

  it("an_empty_list_says_so", async () => {
    await open("linkedList");
    type("Position", "0");
    for (let i = 0; i < 3; i++) click("Delete at position");
    click("Delete at position");
    expect(sentence()).toBe("The list is empty, so there is nothing to delete.");
    expect(nodes()).toEqual([]);
    expect(screen.getByText("Step 1 of 1")).toBeTruthy();
  });

  it("unmounting_clears_the_timer_and_unsubscribes", async () => {
    const { unmount } = await open();
    click("Play");
    expect(vi.getTimerCount()).toBe(1);
    unmount();
    await act(async () => {});
    expect(vi.getTimerCount()).toBe(0);
    expect(api.unlisten).toHaveBeenCalledTimes(1);
  });
});
