import React from "react";
import { Activity, FolderOpen, LineChart, SlidersHorizontal } from "lucide-react";
import { useI18n } from "../i18n";

export type MobileTab = "files" | "plot" | "analyze" | "inspect";

interface MobileNavProps {
  activeTab: MobileTab;
  onChangeTab: (tab: MobileTab) => void;
}

export const MobileNav: React.FC<MobileNavProps> = ({ activeTab, onChangeTab }) => {
  const { t } = useI18n();
  const items: { id: MobileTab; label: string; Icon: typeof FolderOpen }[] = [
    { id: "files", label: t("mobile.files"), Icon: FolderOpen },
    { id: "plot", label: t("mobile.plot"), Icon: LineChart },
    { id: "analyze", label: t("mobile.analyze"), Icon: Activity },
    { id: "inspect", label: t("mobile.inspect"), Icon: SlidersHorizontal },
  ];

  return (
    <nav
      className="ec-panel md:hidden grid grid-cols-4 border-t shrink-0"
      style={{
        borderColor: "var(--ec-border)",
        paddingBottom: "max(6px, env(safe-area-inset-bottom))",
      }}
    >
      {items.map(({ id, label, Icon }) => {
        const active = activeTab === id;
        return (
          <button
            key={id}
            type="button"
            onClick={() => onChangeTab(id)}
            className="flex flex-col items-center justify-center py-2 gap-0.5 text-[11px] font-medium cursor-pointer"
            style={{ color: active ? "var(--ec-accent)" : "var(--ec-text-muted)" }}
          >
            <Icon size={18} />
            <span>{label}</span>
          </button>
        );
      })}
    </nav>
  );
};
