const connectionStatus = document.getElementById('status');
const jobError = document.getElementById('job-error');
const jobList = document.getElementById('jobs');
const rows = new Map();
let timer;
let closed = false;
window.addEventListener('pagehide', () => { closed = true; clearTimeout(timer); });

function displayName(name) {
  return name.replace(/(?:_(?:transkun|lazymidi))+(?=(?:_\d+)?(?:_sheets|_hands)?(?:_import_[a-f0-9]{12})?\s*(?:\.(?:mid|midi|txt))?$)/i, '');
}

function showJob({status, cancel}, data) {
  switch (data?.status) {
    case 'queued': status.textContent = 'Queued'; break;
    case 'processing': status.textContent = data.progress || 'Processing'; break;
    case 'completed': status.textContent = data.midi_name ? displayName(data.midi_name) : 'Added to Library'; break;
    case 'cancelled': status.textContent = 'Cancelled'; break;
    default: status.textContent = data?.error || 'Could not check conversion.';
  }
  const active = data?.status === 'queued' || data?.status === 'processing';
  cancel.hidden = !active;
  cancel.disabled = ['completed', 'cancelled', 'error'].includes(data?.status);
  return active;
}

function jobRow({id, title}) {
  if (rows.has(id)) return rows.get(id);
  const item = document.createElement('li');
  const details = document.createElement('div');
  const label = document.createElement('strong');
  const status = document.createElement('p');
  const cancel = document.createElement('button');
  label.textContent = displayName(title);
  cancel.type = 'button';
  cancel.textContent = 'Cancel';
  cancel.setAttribute('aria-label', `Cancel ${label.textContent}`);
  cancel.hidden = true;
  const row = {item, status, cancel};
  cancel.addEventListener('click', async () => {
    cancel.disabled = true;
    try {
      const result = await chrome.runtime.sendMessage({action:'convertStop', taskId:id});
      if (!result?.success) throw new Error(result?.error || 'Could not cancel conversion.');
      showJob(row, result.data);
    } catch (error) {
      jobError.textContent = error.message;
      cancel.disabled = false;
    }
  });
  details.append(label, status);
  item.append(details, cancel);
  jobList.append(item);
  rows.set(id, row);
  return row;
}

async function updateJob(job, connected) {
  const row = jobRow(job);
  const {status, cancel} = row;
  if (cancel.disabled) return !cancel.hidden;
  if (!connected) {
    status.textContent = 'Waiting for lazymidi…';
    cancel.hidden = true;
    return false;
  }
  try {
    const result = await chrome.runtime.sendMessage({action:'convertStatus', taskId:job.id});
    // A stop request may already have returned the final result.
    if (cancel.disabled) return !cancel.hidden;
    if (!result?.success) throw new Error(result?.error || 'Could not check conversion.');
    return showJob(row, result.data);
  } catch (error) {
    if (cancel.disabled) return !cancel.hidden;
    status.textContent = error.message;
    cancel.hidden = true;
    return false;
  }
}

async function progress() {
  try {
    const connection = await chrome.runtime.sendMessage({action:'ping'});
    const connected = !!connection?.alive;
    connectionStatus.textContent = connected ? 'Connected to lazymidi.' : 'Open lazymidi and enable Converter in Settings.';
    const stored = await chrome.storage.session.get(['conversionJobs', 'lastJobId', 'jobError']);
    const jobs = stored.conversionJobs ?? (stored.lastJobId ? [{id:stored.lastJobId, title:'Conversion'}] : []);
    jobError.textContent = stored.jobError || '';
    const ids = new Set(jobs.map(job => job.id));
    for (const [id, row] of rows) {
      if (!ids.has(id)) { row.item.remove(); rows.delete(id); }
    }
    const active = await Promise.all(jobs.map(job => updateJob(job, connected)));
    if (connected || stored.jobError) await chrome.action.setBadgeText({text:active.some(Boolean) ? '…' : ''});
  } catch (error) {
    jobError.textContent = error.message;
  }
  if (!closed) timer = setTimeout(progress, 2000);
}
void progress();
