import FoldersCard from '../settings/FoldersCard.jsx';
import LibrariesCard from '../settings/LibrariesCard.jsx';
import ModulesCard from '../settings/ModulesCard.jsx';
import LimitsCard from '../settings/LimitsCard.jsx';
import UpdateCard from '../settings/UpdateCard.jsx';
import PortalCard from '../settings/PortalCard.jsx';
import BackupCard from '../settings/BackupCard.jsx';

export default function MachinePage({ active }) {
  return <>
    <FoldersCard />
    <LibrariesCard active={active} />
    <ModulesCard active={active} />
    <LimitsCard active={active} />
    <UpdateCard active={active} />
    <PortalCard active={active} />
    <BackupCard active={active} />
  </>;
}
