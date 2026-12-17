import { useState } from 'react';
import {
  Camera,
  SlidersHorizontal,
  BrainCircuit,
  Zap,
  Palette,
  Database,
  Users,
  GraduationCap,
  type LucideIcon,
} from 'lucide-react';

import { useAuthStore } from '../store/useAuthStore';
import EngineSettings from './settings/EngineSettings';
import CamerasSettings from './settings/CamerasSettings';
import DisplayKeySettings from './settings/DisplayKeySettings';
import TuningSettings from './settings/TuningSettings';
import CorrectionMemorySettings from './settings/CorrectionMemorySettings';
import OcrTrainingSettings from './settings/OcrTrainingSettings';
import BrandingSettings from './settings/BrandingSettings';
import StorageSettings from './settings/StorageSettings';
import UserManagement from './settings/UserManagement';

interface Section {
  id: string;
  label: string;
  hint: string;
  icon: LucideIcon;
  content: React.ReactNode;
}

const SECTIONS: Section[] = [
  {
    id: 'kamera',
    label: 'Kamera & Area',
    hint: 'RTSP, FPS, ROI, area dikecualikan',
    icon: Camera,
    content: <CamerasSettings />,
  },
  {
    id: 'deteksi',
    label: 'Deteksi',
    hint: 'Voting, jeda, ambang keyakinan',
    icon: SlidersHorizontal,
    content: <TuningSettings />,
  },
  {
    id: 'pembelajaran',
    label: 'Pembelajaran Koreksi',
    hint: 'Kamus dari koreksi History',
    icon: BrainCircuit,
    content: <CorrectionMemorySettings />,
  },
  {
    id: 'pelatihan-ocr',
    label: 'Pelatihan Model OCR',
    hint: 'Latih & pantau model (GPU host)',
    icon: GraduationCap,
    content: <OcrTrainingSettings />,
  },
  {
    id: 'gerbang',
    label: 'Gerbang & Notifikasi',
    hint: 'Webhook, buka gerbang, confidence',
    icon: Zap,
    content: <EngineSettings />,
  },
  {
    id: 'tampilan',
    label: 'Tampilan & Kios',
    hint: 'Branding, layar display, display key',
    icon: Palette,
    content: (
      <div className="space-y-6">
        <BrandingSettings />
        <DisplayKeySettings />
      </div>
    ),
  },
  {
    id: 'penyimpanan',
    label: 'Penyimpanan',
    hint: 'Retensi snapshot & riwayat',
    icon: Database,
    content: <StorageSettings />,
  },
  {
    id: 'pengguna',
    label: 'Pengguna',
    hint: 'Akun admin & operator',
    icon: Users,
    content: <UserManagement />,
  },
];

export default function Settings() {
  const { isAdmin } = useAuthStore();
  const [activeId, setActiveId] = useState<string>(() => {
    const saved = localStorage.getItem('settings_section');
    return SECTIONS.some((s) => s.id === saved) ? (saved as string) : 'kamera';
  });

  if (!isAdmin) {
    return (
      <div className="flex items-center justify-center h-full">
        <p className="text-lg text-muted-foreground">You do not have permission to access this page.</p>
      </div>
    );
  }

  const active = SECTIONS.find((s) => s.id === activeId) ?? SECTIONS[0];

  const select = (id: string) => {
    setActiveId(id);
    localStorage.setItem('settings_section', id);
  };

  return (
    <div className="flex flex-col gap-4 md:flex-row md:items-start md:gap-6 w-full">
      {/* Submenu samping (desktop) / baris gulir (mobile) */}
      <nav
        aria-label="Menu pengaturan"
        className="flex w-full shrink-0 gap-1 overflow-x-auto pb-1 md:sticky md:top-2 md:w-56 md:flex-col md:overflow-visible md:pb-0"
      >
        {SECTIONS.map((section) => {
          const Icon = section.icon;
          const isActive = section.id === active.id;
          return (
            <button
              key={section.id}
              type="button"
              onClick={() => select(section.id)}
              aria-current={isActive ? 'page' : undefined}
              className={`flex shrink-0 items-start gap-2.5 rounded-lg px-3 py-2 text-left text-sm transition-colors md:w-full ${
                isActive
                  ? 'bg-muted font-medium text-foreground'
                  : 'text-muted-foreground hover:bg-muted/60 hover:text-foreground'
              }`}
            >
              <Icon
                className={`mt-0.5 h-4 w-4 shrink-0 ${isActive ? 'text-primary' : ''}`}
              />
              <span className="flex flex-col">
                <span className="whitespace-nowrap">{section.label}</span>
                <span className="hidden text-[11px] font-normal text-muted-foreground md:block">
                  {section.hint}
                </span>
              </span>
            </button>
          );
        })}
      </nav>

      <div className="min-w-0 flex-1">
        <div className="mb-3 md:hidden">
          <h2 className="text-base font-semibold">{active.label}</h2>
          <p className="text-xs text-muted-foreground">{active.hint}</p>
        </div>
        {active.content}
      </div>
    </div>
  );
}
