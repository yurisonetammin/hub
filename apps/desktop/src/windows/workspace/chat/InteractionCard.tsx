export interface ApprovalCard {
  token: string;
  description: string;
  allow: boolean;
  high_risk?: boolean;
}

export function InteractionCard({ approval, disabled, risk, allow, deny, onDecide }: {
  approval: ApprovalCard;
  disabled: boolean;
  risk: string;
  allow: string;
  deny: string;
  onDecide: (accept: boolean) => void;
}) {
  return <div className="wb-stage-form wb-approval" role="group" data-risk={approval.high_risk ? "high" : "normal"}>
    <div>
      {approval.high_risk && <strong className="wb-risk">{risk}</strong>}
      <p>{approval.description}</p>
    </div>
    {(approval.allow ? [false, true] : [false]).map(accept => <button key={String(accept)} type="button" disabled={disabled} onClick={() => onDecide(accept)}>
      {accept ? allow : deny}
    </button>)}
  </div>;
}
