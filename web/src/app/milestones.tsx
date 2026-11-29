import type { FunctionComponent } from "react";
import type { Host } from "@conductor/core/fold/host";
import { MilestoneList } from "#ui/app/milestone-list.tsx";
import { projectMilestones } from "@conductor/core/view/milestones";

const closedHeading = "Closed";
const none = 0;

const Milestones: FunctionComponent<{ readonly host: Host }> = ({ host }) =>
  projectMilestones(host).map((shown) => (
    <section className="milestones" data-project={shown.project} key={shown.project}>
      <h3>{shown.title}</h3>
      {shown.failure === undefined ? undefined : (
        <p className="milestones-failure">{shown.failure}</p>
      )}
      <MilestoneList rows={shown.open} state="open" />
      {shown.closed.length === none ? undefined : (
        <>
          <h4>{closedHeading}</h4>
          <MilestoneList rows={shown.closed} state="closed" />
        </>
      )}
    </section>
  ));

export { Milestones };
