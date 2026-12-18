import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ReactNode } from "react";
import { expect, test, vi } from "vitest";
import { Modal } from "./Modal";

function dialog(body: ReactNode, actions?: (ok: () => void, other: () => void) => ReactNode) {
  const ok = vi.fn();
  const other = vi.fn();
  const user = userEvent.setup();
  render(
    <Modal
      title="Things"
      onCancel={() => {}}
      actions={
        actions ? (
          actions(ok, other)
        ) : (
          <>
            <button type="button" className="button" onClick={other}>
              Cancel
            </button>
            <button type="button" className="button button-primary" onClick={ok}>
              OK
            </button>
          </>
        )
      }
    >
      {body}
    </Modal>,
  );
  return { ok, other, user };
}

test("Enter in a field presses the primary button", async () => {
  const { ok, other, user } = dialog(<input aria-label="Name" data-autofocus />);
  await user.keyboard("{Enter}");
  expect(ok).toHaveBeenCalledTimes(1);
  expect(other).not.toHaveBeenCalled();
});

test("Enter with the dialog itself focused presses the primary button", async () => {
  const { ok, user } = dialog(<p>Sure?</p>);
  expect(document.activeElement).toBe(screen.getByRole("dialog"));
  await user.keyboard("{Enter}");
  expect(ok).toHaveBeenCalledTimes(1);
});

test("Enter on another button presses only that button", async () => {
  const { ok, other, user } = dialog(<input aria-label="Name" data-autofocus />);
  screen.getByRole("button", { name: "Cancel" }).focus();
  await user.keyboard("{Enter}");
  expect(other).toHaveBeenCalledTimes(1);
  expect(ok).not.toHaveBeenCalled();
});

test("Enter in a text area, a select, a list or an open combobox does not submit", async () => {
  const { ok, user } = dialog(
    <>
      <textarea aria-label="Note" />
      <select aria-label="Kind">
        <option>One</option>
      </select>
      <div role="listbox" aria-label="Pick" tabIndex={0}>
        <div role="option" aria-selected="false" tabIndex={-1}>
          One
        </div>
      </div>
      <input aria-label="Find" role="combobox" aria-expanded="true" aria-controls="x" />
      <input aria-label="Closed" role="combobox" aria-expanded="false" aria-controls="x" />
    </>,
  );
  for (const name of ["Note", "Kind", "Pick", "Find"]) {
    (screen.getByLabelText(name) as HTMLElement).focus();
    await user.keyboard("{Enter}");
  }
  expect(ok).not.toHaveBeenCalled();
  screen.getByLabelText("Closed").focus();
  await user.keyboard("{Enter}");
  expect(ok).toHaveBeenCalledTimes(1);
});

test("Enter with a modifier, or while composing text, does not submit", async () => {
  const { ok, user } = dialog(<input aria-label="Name" data-autofocus />);
  await user.keyboard("{Shift>}{Enter}{/Shift}{Control>}{Enter}{/Control}{Alt>}{Enter}{/Alt}");
  fireEvent.keyDown(screen.getByLabelText("Name"), { key: "Enter", isComposing: true });
  expect(ok).not.toHaveBeenCalled();
});

test("a disabled primary button does not run", async () => {
  const { ok, user } = dialog(<input aria-label="Name" data-autofocus />, (ok) => (
    <button type="button" className="button button-primary" disabled onClick={ok}>
      OK
    </button>
  ));
  await user.keyboard("{Enter}");
  expect(ok).not.toHaveBeenCalled();
});

test("Enter never presses a danger button", async () => {
  const { ok, user } = dialog(<input aria-label="Name" data-autofocus />, (ok) => (
    <button type="button" className="button button-danger" onClick={ok}>
      Delete
    </button>
  ));
  await user.keyboard("{Enter}");
  expect(ok).not.toHaveBeenCalled();
});

test("beside a danger button, Enter presses the primary one", async () => {
  const { ok, other, user } = dialog(<input aria-label="Name" data-autofocus />, (ok, other) => (
    <>
      <button type="button" className="button button-danger" onClick={other}>
        Delete
      </button>
      <button type="button" className="button button-primary" onClick={ok}>
        Done
      </button>
    </>
  ));
  await user.keyboard("{Enter}");
  expect(ok).toHaveBeenCalledTimes(1);
  expect(other).not.toHaveBeenCalled();
});

test("a field that takes Enter itself does not submit too", async () => {
  const own = vi.fn();
  const { ok, user } = dialog(
    <input
      aria-label="Name"
      data-autofocus
      onKeyDown={(event) => {
        if (event.key !== "Enter") return;
        event.preventDefault();
        own();
      }}
    />,
  );
  await user.keyboard("{Enter}");
  expect(own).toHaveBeenCalledTimes(1);
  expect(ok).not.toHaveBeenCalled();
});

test("a form in the dialog submits once, by itself", async () => {
  const sent = vi.fn((event: { preventDefault(): void }) => event.preventDefault());
  const { user } = dialog(
    <form id="f" onSubmit={sent}>
      <input aria-label="Name" data-autofocus />
    </form>,
    () => (
      <button type="submit" form="f" className="button button-primary">
        Go
      </button>
    ),
  );
  await user.keyboard("{Enter}");
  expect(sent).toHaveBeenCalledTimes(1);
});
