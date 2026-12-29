import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { I18nProvider } from "../../i18n";
import type { AppError } from "../../ipc";
import { NameField } from "./NameField";

afterEach(cleanup);

function show(onRename: (name: string) => Promise<AppError | null>) {
  const onClose = vi.fn();
  render(
    <I18nProvider locale="fr">
      <NameField name="note.txt" isFolder={false} onRename={onRename} onClose={onClose} />
    </I18nProvider>,
  );
  return { field: screen.getByRole<HTMLInputElement>("textbox"), onClose };
}

describe("NameField", () => {
  it("selects the name without its extension", () => {
    const { field } = show(async () => null);
    expect(document.activeElement).toBe(field);
    expect([field.selectionStart, field.selectionEnd]).toEqual([0, 4]);
  });

  it("renames once, though the field also loses the focus", async () => {
    const onRename = vi.fn(async () => null);
    const { field, onClose } = show(onRename);
    fireEvent.change(field, { target: { value: " lettre.txt " } });
    fireEvent.keyDown(field, { key: "Enter" });
    await act(async () => fireEvent.blur(field));
    expect(onRename).toHaveBeenCalledExactlyOnceWith("lettre.txt");
    expect(onClose).toHaveBeenCalledExactlyOnceWith(true);
  });

  it("does nothing for Escape, or for the same name", async () => {
    const onRename = vi.fn(async () => null);
    const { field, onClose } = show(onRename);
    await act(async () => fireEvent.blur(field));
    fireEvent.change(field, { target: { value: "x" } });
    fireEvent.keyDown(field, { key: "Escape" });
    expect(onRename).not.toHaveBeenCalled();
    expect(onClose).toHaveBeenCalled();
  });

  it("keeps a refused name, and says why", async () => {
    const { field, onClose } = show(async () => ({ kind: "nameTaken", name: "a.txt" }));
    fireEvent.change(field, { target: { value: "a.txt" } });
    await act(async () => fireEvent.keyDown(field, { key: "Enter" }));
    expect(screen.getByRole("alert").textContent).toContain("a.txt");
    expect(onClose).not.toHaveBeenCalled();
    // leaving it then gives up
    await act(async () => fireEvent.blur(field));
    expect(onClose).toHaveBeenCalledExactlyOnceWith(false);
  });
});
