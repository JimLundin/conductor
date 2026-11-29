import type { MilestoneEntry, Project } from "@conductor/core/schemas/index";
import type { Host } from "@conductor/core/fold/host";

const none = 0;

interface MilestoneRow {
  readonly title: string;
  readonly due: string | undefined;
  readonly done: number;
  readonly total: number;
  readonly count: string;
}

interface ProjectMilestones {
  readonly project: Project["id"];
  readonly title: string;
  readonly open: ReadonlyArray<MilestoneRow>;
  readonly closed: ReadonlyArray<MilestoneRow>;
  readonly failure: string | undefined;
}

const rowOf = (milestone: MilestoneEntry): MilestoneRow => {
  const total = milestone.open + milestone.closed;
  return {
    count: `${String(milestone.closed)} of ${String(total)} done`,
    done: milestone.closed,
    due: milestone.due === null ? undefined : `Due ${milestone.due}`,
    title: milestone.title,
    total,
  };
};

const rowsIn = (project: Project, state: MilestoneEntry["state"]): ReadonlyArray<MilestoneRow> =>
  project.milestones
    .filter((milestone) => milestone.state === state)
    .map((milestone) => rowOf(milestone));

const projectMilestones = (host: Host): ReadonlyArray<ProjectMilestones> =>
  host.projects
    .filter((project) => project.milestones.length > none || project.milestones_failure !== null)
    .map((project) => ({
      closed: rowsIn(project, "closed"),
      failure:
        project.milestones_failure === null
          ? undefined
          : `Couldn't read the milestones: ${project.milestones_failure}`,
      open: rowsIn(project, "open"),
      project: project.id,
      title: project.title,
    }));

export { projectMilestones };
export type { MilestoneRow };
