/* Shared job execution hook: wraps useJob() with unified start, cancel, reset, error, and callbacks. */
import { useCallback, useEffect, useRef } from 'react';
import { api } from '../lib/api.js';
import { useJob, cancelJob } from '../components/job.jsx';

export function useJobRunner(endpoint, opts = {}) {
  const job = useJob();
  const optsRef = useRef(opts);
  optsRef.current = opts;
  const endpointRef = useRef(endpoint);
  endpointRef.current = endpoint;

  const lastError = useRef(null);
  const error = job.state?.error || '';

  useEffect(() => {
    if (error && error !== lastError.current) {
      lastError.current = error;
      optsRef.current.onError?.(error);
    } else if (!error) {
      lastError.current = null;
    }
  }, [error]);

  const start = useCallback(async (args) => {
    const ep = endpointRef.current;
    const { buildBody, method, onDone } = optsRef.current;
    const req = typeof ep === 'function'
      ? () => ep(args)
      : () => {
        const body = buildBody ? buildBody(args) : args;
        return api(ep, body !== undefined ? { method, body } : { method });
      };
    const result = await job.run(req);
    if (result) onDone?.(result);
    return result;
  }, [job.run]);

  const cancel = useCallback(() => {
    const id = job.state?.job?.id;
    if (id) return cancelJob(id);
    return Promise.resolve();
  }, [job.state]);

  return {
    state: job.state,
    busy: job.busy,
    error,
    start,
    cancel,
    reset: job.clear,
    run: job.run,
    fail: job.fail,
    clear: job.clear,
  };
}
