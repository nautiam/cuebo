import { type FormEvent, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { type BackendError, errorText } from "../backend/port";
import { Modal } from "../components/Modal";
import { useDocument } from "../document/store";
import { useSession } from "../project/session";
import { useServices } from "../services";
import "./settings.css";
import { useUi } from "./ui";

function asError(reason: unknown): BackendError {
  if (typeof reason === "object" && reason !== null && "code" in reason) {
    return reason as BackendError;
  }
  return { code: "io", message: String(reason) };
}

function ErrorText({ error }: { error: BackendError }) {
  const { t } = useTranslation();
  return (
    <p className="field-error" role="alert">
      {error.code === "invalidName"
        ? t("templates.invalidName")
        : errorText(error, t(`errors.${error.code}`))}
    </p>
  );
}

export function SaveTemplateDialog() {
  const open = useUi((state) => state.saveTemplateOpen);
  return open ? <SaveTemplateForm /> : null;
}

function SaveTemplateForm() {
  const { t } = useTranslation();
  const { backend } = useServices();
  const [name, setName] = useState("");
  const [error, setError] = useState<BackendError | null>(null);
  const [replacing, setReplacing] = useState(false);
  const close = () => useUi.setState({ saveTemplateOpen: false });

  const save = async (mode: "create" | "replace") => {
    const types = useDocument.getState().document.cueTypes.map(({ name, color, osc }) => ({
      name,
      color,
      osc,
    }));
    try {
      await backend.saveTemplate(name, types, mode);
    } catch (reason) {
      const failure = asError(reason);
      setReplacing(false);
      if (failure.code === "exists" && mode === "create") setReplacing(true);
      else setError(failure);
      return;
    }
    close();
    useSession.setState({ notice: { kind: "info", key: "templates.saved", values: { name } } });
  };

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (name.trim()) void save("create");
  };

  // Two dialogs, not one that changes: each must get the keyboard when it appears.
  if (replacing) {
    return (
      <Modal
        key="replace"
        title={t("templates.replaceTitle", { name })}
        onCancel={() => setReplacing(false)}
        actions={
          <>
            <button type="button" className="button" onClick={() => setReplacing(false)}>
              {t("unsaved.cancel")}
            </button>
            <button
              type="button"
              className="button button-primary"
              data-autofocus
              onClick={() => void save("replace")}
            >
              {t("templates.replace")}
            </button>
          </>
        }
      >
        <p className="modal-body">{t("templates.replaceBody")}</p>
      </Modal>
    );
  }

  return (
    <Modal
      key="save"
      title={t("templates.saveTitle")}
      onCancel={close}
      actions={
        <>
          <button type="button" className="button" onClick={close}>
            {t("unsaved.cancel")}
          </button>
          <button
            type="submit"
            form="save-template"
            className="button button-primary"
            disabled={!name.trim()}
          >
            {t("templates.saveButton")}
          </button>
        </>
      }
    >
      <form id="save-template" onSubmit={submit}>
        <label className="field">
          {t("templates.name")}
          <input
            type="text"
            value={name}
            data-autofocus
            aria-invalid={error?.code === "invalidName" ? true : undefined}
            onChange={(event) => {
              setName(event.target.value);
              setError(null);
            }}
          />
        </label>
        {error ? <ErrorText error={error} /> : null}
      </form>
    </Modal>
  );
}

export function LoadTemplateDialog() {
  const open = useUi((state) => state.loadTemplateOpen);
  return open ? <LoadTemplateForm /> : null;
}

function LoadTemplateForm() {
  const { t } = useTranslation();
  const { backend } = useServices();
  const [names, setNames] = useState<string[] | null>(null);
  const [chosen, setChosen] = useState<string | null>(null);
  const [error, setError] = useState<BackendError | null>(null);
  const close = () => useUi.setState({ loadTemplateOpen: false });

  useEffect(() => {
    let current = true;
    backend.listTemplates().then(
      (found) => current && setNames(found),
      () => current && setNames([]),
    );
    return () => {
      current = false;
    };
  }, [backend]);

  const load = async (event: FormEvent) => {
    event.preventDefault();
    if (chosen === null) return;
    let types: Awaited<ReturnType<typeof backend.loadTemplate>>;
    try {
      types = await backend.loadTemplate(chosen);
    } catch (reason) {
      setError(asError(reason));
      return;
    }
    const count = useDocument.getState().addTemplateTypes(types);
    close();
    const key = count === 0 ? "templates.alreadyThere" : "templates.loaded";
    useSession.setState({ notice: { kind: "info", key, values: { count, name: chosen } } });
  };

  return (
    <Modal
      title={t("templates.loadTitle")}
      onCancel={close}
      actions={
        <>
          <button type="button" className="button" onClick={close}>
            {t("unsaved.cancel")}
          </button>
          <button
            type="submit"
            form="load-template"
            className="button button-primary"
            disabled={chosen === null}
          >
            {t("templates.loadButton")}
          </button>
        </>
      }
    >
      <form id="load-template" onSubmit={(event) => void load(event)}>
        {names?.length === 0 ? <p className="modal-body">{t("templates.none")}</p> : null}
        {names && names.length > 0 ? (
          <fieldset className="settings-choices">
            <legend>{t("templates.loadHint")}</legend>
            {names.map((name) => (
              <label key={name}>
                <input
                  type="radio"
                  name="template"
                  checked={chosen === name}
                  onChange={() => {
                    setChosen(name);
                    setError(null);
                  }}
                />
                {name}
              </label>
            ))}
          </fieldset>
        ) : null}
        {error ? <ErrorText error={error} /> : null}
      </form>
    </Modal>
  );
}
