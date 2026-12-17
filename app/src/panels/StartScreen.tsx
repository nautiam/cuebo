import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import mark from "../assets/brand/cuebo-mark_nen-toi.svg";
import "../components/ui.css";
import { DEFAULT_CUE_TYPES } from "../document/defaults";
import { useServices } from "../services";
import { useSettings } from "../settings/store";
import "./StartScreen.css";

// Where the pins sit on the decorative timeline, in percent.
const PIN_POSITIONS = [6, 19, 27, 44, 58, 71, 90];

function folderOf(path: string, fileName: string): string {
  return path.slice(0, path.length - fileName.length).replace(/[\\/]$/, "");
}

export function StartScreen() {
  const { t } = useTranslation();
  const { backend, lifecycle } = useServices();
  const recents = useSettings((state) => state.settings.recentProjects);
  const [templates, setTemplates] = useState<string[]>([]);
  // "" stands for the default cue types.
  const [template, setTemplate] = useState("");

  useEffect(() => {
    let current = true;
    backend.listTemplates().then(
      (names) => current && setTemplates(names),
      () => {},
    );
    return () => {
      current = false;
    };
  }, [backend]);

  return (
    <main className="start">
      <section className="start-recent" aria-labelledby="start-recent-title">
        <h2 id="start-recent-title" className="panel-title">
          {t("start.recent")}
        </h2>
        {recents.length === 0 ? (
          <p className="hint">{t("start.noRecent")}</p>
        ) : (
          <ul className="start-list">
            {recents.map((path) => {
              const name = backend.fileName(path);
              return (
                <li key={path}>
                  <button type="button" onClick={() => void lifecycle.openProject(path)}>
                    <span className="start-file">{name}</span>
                    <span className="start-folder">{folderOf(path, name)}</span>
                  </button>
                </li>
              );
            })}
          </ul>
        )}
      </section>
      <section className="start-main">
        <img className="start-mark" src={mark} alt="" />
        <h1 className="start-name">Cuebo</h1>
        <div className="start-rail" aria-hidden="true">
          {DEFAULT_CUE_TYPES.map((type, index) => (
            <i
              key={type.name}
              style={{ left: `${PIN_POSITIONS[index] ?? 0}%`, background: type.color }}
            />
          ))}
        </div>
        <p className="start-tagline">{t("start.tagline")}</p>
        <div className="start-actions">
          <button
            type="button"
            className="button button-primary"
            onClick={() => void lifecycle.newProject(template || undefined)}
          >
            {t("project.new")}
          </button>
          <select
            className="start-template"
            aria-label={t("start.cueTypes")}
            title={t("start.cueTypes")}
            value={template}
            onChange={(event) => setTemplate(event.target.value)}
          >
            <option value="">{t("start.defaultTypes")}</option>
            {templates.map((name) => (
              <option key={name} value={name}>
                {name}
              </option>
            ))}
          </select>
          <button type="button" className="button" onClick={() => void lifecycle.openProject()}>
            {t("project.open")}
          </button>
        </div>
      </section>
    </main>
  );
}
