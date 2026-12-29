/* Current step of a running job; percent and time left when the step can measure them. */
import { tx, fromServer } from '../i18n/core.js';
export const timeLeft = job => {
  if (!job.percent || job.percent < 5 || job.percent >= 100) return '';
  const s = job.stepSeconds * (100 - job.percent) / job.percent;
  return s < 60 ? tx('ABOUT_SECONDS_LEFT', Math.max(1, Math.round(s))) : tx('ABOUT_MINUTES_LEFT', Math.round(s / 60));
};

export const stepText = job => [fromServer(job.stepCode, job.stepArgs, job.step), job.percent != null && job.percent + '%', timeLeft(job)].filter(Boolean).join(' · ');

export default function Progress({ job }) {
  return <>{stepText(job)}…<div className="bar">{job.percent != null ? <i style={{ animation: 'none', width: job.percent + '%' }} /> : <i />}</div></>;
}
