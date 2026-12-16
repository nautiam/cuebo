import { useTranslation } from "react-i18next";
import { Menu } from "../components/Menu";
import { useServices } from "../services";
import { requestExport, requestImport } from "../shortcuts/actions";
import { useShowMode } from "../show/showMode";
import { useUi } from "./ui";

export function ProjectMenu() {
  const { t } = useTranslation();
  const { lifecycle } = useServices();
  const locked = useShowMode((state) => state.on);
  return (
    <Menu
      label={t("project.menu")}
      items={[
        [t("project.new"), () => lifecycle.newProject()],
        [t("project.open"), () => lifecycle.openProject()],
        [t("project.save"), lifecycle.save],
        [t("project.saveAs"), lifecycle.saveAs],
        [t("import.menu"), requestImport, locked],
        [t("export.menu"), requestExport],
        [t("templates.save"), () => useUi.setState({ saveTemplateOpen: true })],
        [t("templates.load"), () => useUi.setState({ loadTemplateOpen: true }), locked],
        [t("project.close"), lifecycle.closeToStart],
      ]}
    />
  );
}
