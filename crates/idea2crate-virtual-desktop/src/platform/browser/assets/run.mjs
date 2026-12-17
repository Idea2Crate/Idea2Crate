import {pageToken} from './install.mjs';
import {startDesktop, desktopFailed} from './workspace.mjs';

// Reuse immutable files within a page; reloads must see fresh mount metadata.
startDesktop(`session/${pageToken()}/`).catch(desktopFailed);
