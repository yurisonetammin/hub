import { useI18n } from "../../i18n";
import { describeInputParts, extractCommand } from "./approvalInput";

/**
 * The approval card's input area: the command from the structured input first
 * (the summary alone often hides it), then any image inputs as text, then the
 * summary the client sent.
 */
export function ApprovalInputBlock({
  summary,
  rawArgs,
}: {
  summary: string;
  rawArgs: unknown;
}) {
  const { t } = useI18n();
  const command = extractCommand(rawArgs);
  const imageParts = describeInputParts(rawArgs, t("approval.image_unnamed")).filter(
    (part) => part.kind === "image",
  );

  return (
    <>
      {command && (
        <div className="mt-2">
          <div className="mb-1 text-[10.5px] font-medium uppercase tracking-wide text-slate-400">
            {t("approval.command_label")}
          </div>
          <div className="whitespace-pre-wrap break-all rounded-lg border border-sky-400/30 bg-slate-950/90 px-2.5 py-2 font-mono text-[11.5px] leading-relaxed text-sky-100">
            {command}
          </div>
        </div>
      )}

      {imageParts.length > 0 && (
        <ul className="mt-1.5 space-y-0.5 text-[10.5px] text-slate-300">
          {imageParts.map((part, index) => (
            <li key={`${part.text}-${index}`}>
              {t("approval.image_input", { name: part.text })}
            </li>
          ))}
        </ul>
      )}

      <div className="mt-2 break-all rounded-lg border border-slate-700/70 bg-slate-950/85 px-2.5 py-2 font-mono text-[11.5px] leading-relaxed text-slate-100">
        {summary}
      </div>
    </>
  );
}
