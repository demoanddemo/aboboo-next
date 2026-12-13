import {defineConfig} from '@playwright/test';
export default defineConfig({testDir:'./e2e',timeout:30000,use:{browserName:'chromium',channel:'chrome',baseURL:'http://127.0.0.1:4173'},webServer:{command:'npm run dev -- --host 127.0.0.1 --port 4173 --strictPort',url:'http://127.0.0.1:4173',reuseExistingServer:false},reporter:'list'});
