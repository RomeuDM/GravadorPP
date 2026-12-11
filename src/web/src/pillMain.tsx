import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import './index.css';
import { PillApp } from './PillApp';

createRoot(document.getElementById('pill-root')!).render(
  <StrictMode>
    <PillApp />
  </StrictMode>
);
