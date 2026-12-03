import { useState } from "react";
import { useI18n } from "../../i18n";
import type { HeatmapResponse, StatisticsResponse } from "../../types";
import { DayCalendar } from "./DayCalendar";
import { HourGrid } from "./HourGrid";
import { pickLang } from "./statsHelpers";

export interface ActivityCardProps {
  yearData: StatisticsResponse | null;
  heatmap: HeatmapResponse | null;
  selectedDay: string | null;
  onSelectDay: (day: string) => void;
  focus: { fromMs: number; toMs: number } | null;
  light: boolean;
}

export function ActivityCard({
  yearData,
  heatmap,
  selectedDay,
  onSelectDay,
  focus,
  light,
}: ActivityCardProps) {
  const { t, resolvedLang } = useI18n();
  const [view, setView] = useState<"days" | "hours">("days");

  const subtitle =
    view === "days"
      ? pickLang(
          resolvedLang,
          "每天的 Token · 悬停看 Agent 和模型，点击单独查看这一天",
          "Tokens per day · hover for agents, click a day to inspect it alone",
          "日ごとの Token · ホバーで詳細、クリックでその日だけを表示",
        )
      : pickLang(
          resolvedLang,
          "按星期与小时统计的 Token 活跃分布（近 30 天）",
          "Tokens by weekday and hour over the last 30 days",
          "曜日・時間帯別の Token 分布（直近 30 日）",
        );

  return (
    <section className="hud-settings-card grid gap-3.5 px-4 py-3.5 min-w-0">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="min-w-0">
          <h2 className="text-[13.5px] font-semibold leading-snug">
            {t("stats.activity_title")}
          </h2>
          <p className="mt-0.5 text-[11.5px]" style={{ color: "var(--hud-text-muted)" }}>
            {subtitle}
          </p>
        </div>

        <div className="hud-segmented shrink-0" role="tablist" aria-label={t("stats.activity_title")}>
          <button
            type="button"
            role="tab"
            aria-selected={view === "days"}
            data-active={view === "days" ? "true" : "false"}
            onClick={() => setView("days")}
            className="cursor-pointer"
          >
            {t("stats.activity_by_day")}
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={view === "hours"}
            data-active={view === "hours" ? "true" : "false"}
            onClick={() => setView("hours")}
            className="cursor-pointer"
          >
            {t("stats.activity_by_hour")}
          </button>
        </div>
      </div>

      {view === "days" ? (
        <DayCalendar
          yearData={yearData}
          selectedDay={selectedDay}
          onSelectDay={onSelectDay}
          focus={focus}
          light={light}
        />
      ) : (
        <HourGrid heatmap={heatmap} light={light} />
      )}
    </section>
  );
}
