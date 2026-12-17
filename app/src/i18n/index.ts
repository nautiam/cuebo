import i18n from "i18next";
import { initReactI18next } from "react-i18next";
import type { Language } from "../backend/port";
import en from "./en.json";
import vi from "./vi.json";

export function resolveLanguage(setting: Language | null, osLanguage: string): Language {
  if (setting) return setting;
  return osLanguage.toLowerCase().startsWith("vi") ? "vi" : "en";
}

export function initI18n(language: Language): typeof i18n {
  if (i18n.isInitialized) {
    void i18n.changeLanguage(language);
    return i18n;
  }
  void i18n.use(initReactI18next).init({
    resources: { en: { translation: en }, vi: { translation: vi } },
    lng: language,
    fallbackLng: "en",
    interpolation: { escapeValue: false },
    initAsync: false,
  });
  // A screen reader picks its voice from the page's lang.
  const tell = (lng: string) => {
    document.documentElement.lang = lng;
  };
  tell(i18n.language);
  i18n.on("languageChanged", tell);
  return i18n;
}
