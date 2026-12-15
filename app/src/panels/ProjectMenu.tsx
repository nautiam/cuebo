import { useTranslation } from "react-i18next";
import { Menu } from "../components/Menu";
import { useServices } from "../services";

export function ProjectMenu() {
  const { t } = useTranslation();
  const { lifecycle } = useServices();
  return (
    <Menu
      label={t("project.menu")}
      items={[
        [t("project.new"), lifecycle.newProject],
        [t("project.open"), () => lifecycle.openProject()],
        [t("project.save"), lifecycle.save],
        [t("project.saveAs"), lifecycle.saveAs],
        [t("project.close"), lifecycle.closeToStart],
      ]}
    />
  );
}
