import { mount } from 'svelte';
import App from './App.svelte';
import './styles/tokens.css';
import './styles/global.css';

const target = document.getElementById('app');

if (!target) {
  throw new Error('BitQuarry could not find its application mount point.');
}

mount(App, { target });
