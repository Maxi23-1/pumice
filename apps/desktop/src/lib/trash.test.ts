import { afterEach, describe, expect, it, vi } from "vitest";

const callRaw = vi.hoisted(() => vi.fn());
vi.mock("../api/client", async (original) => ({ ...(await original<typeof import("../api/client")>()), callRaw }));
vi.mock("../ui/kit", () => ({ confirm: vi.fn() }));

import { ApiError } from "../api/client";
import { toTrash } from "./trash";

const full = () => new ApiError({ code: "trash_unavailable", message: "The trash does not take it" });
afterEach(() => callRaw.mockReset());

describe("deleting", () => {
  it("does not ask when the trash works", async () => {
    callRaw.mockResolvedValueOnce(null);
    const sure = vi.fn();
    expect(await toTrash("instances.delete", { id: "a" }, sure)).toEqual({ result: null, permanent: false });
    expect(sure).not.toHaveBeenCalled();
    expect(callRaw.mock.calls).toEqual([["instances.delete", { id: "a" }]]);
  });

  it("deletes for good only after a yes", async () => {
    callRaw.mockRejectedValueOnce(full()).mockResolvedValueOnce("gone");
    expect(await toTrash("worlds.delete", { world: "w" }, async () => true)).toEqual({ result: "gone", permanent: true });
    expect(callRaw).toHaveBeenLastCalledWith("worlds.delete", { world: "w", permanent: true });

    callRaw.mockReset().mockRejectedValueOnce(full());
    expect(await toTrash("worlds.delete", { world: "w" }, async () => false)).toBeUndefined();
    expect(callRaw).toHaveBeenCalledTimes(1);
  });

  it("passes other errors on", async () => {
    callRaw.mockRejectedValueOnce(new ApiError({ code: "conflict", message: "The game is running" }));
    await expect(toTrash("instances.delete", { id: "a" }, async () => true)).rejects.toThrow("The game is running");
  });
});
