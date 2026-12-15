import { useTranslation } from "react-i18next";
import { Menu } from "../components/Menu";
import { useServices } from "../services";
import { requestImport } from "../shortcuts/actions";
import { useUi } from "./ui";

export function ProjectMenu() {
  const { t } = useTranslation();
  const { lifecycle } = useServices();
  return (
    <Menu
      label={t("project.menu")}
      items={[
        [t("project.new"), () => lifecycle.newProject()],
        [t("project.open"), () => lifecycle.openProject()],
        [t("project.save"), lifecycle.save],
        [t("project.saveAs"), lifecycle.saveAs],
        [t("import.menu"), requestImport],
        [t("templates.save"), () => useUi.setState({ saveTemplateOpen: true })],
        [t("templates.load"), () => useUi.setState({ loadTemplateOpen: true })],
        [t("project.close"), lifecycle.closeToStart],
      ]}
    />
  );
}
