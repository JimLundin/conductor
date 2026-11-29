import type { FunctionComponent } from "react";
import type { MilestoneRow } from "@conductor/core/view/milestones";

interface Props {
  readonly rows: ReadonlyArray<MilestoneRow>;
  readonly state: "open" | "closed";
}

const MilestoneList: FunctionComponent<Props> = ({ rows, state }) => (
  <ul className="milestone-list" data-state={state}>
    {rows.map((row) => (
      <li className="milestone" key={row.title}>
        <span className="milestone-title">{row.title}</span>
        {row.due === undefined ? undefined : <span className="milestone-due">{row.due}</span>}
        <progress max={row.total} value={row.done} />
        <span className="milestone-count">{row.count}</span>
      </li>
    ))}
  </ul>
);

export { MilestoneList };
