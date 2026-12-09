/*
stubs.c -- the minimum the engine expects from the platform, so a single
translation unit of the reference (e.g. common.c) can run headless in the
parity harness. Everything here is deterministic: allocations come from
malloc, error paths print a marker and exit, so both this harness and the
Rust port see the same observable behaviour.

Part of the parity harness; protected.
*/
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "quakedef.h"

/* ---- error paths ---- */
void Sys_Error (char *error, ...)
{
	va_list	argptr;

	fprintf (stdout, "SYSEXIT: ");
	va_start (argptr, error);
	vfprintf (stdout, error, argptr);
	va_end (argptr);
	fprintf (stdout, "\n");
	exit (3);
}

void Sys_Printf (char *fmt, ...)
{
	va_list	argptr;

	fprintf (stdout, "SYSPRINTF: ");
	va_start (argptr, fmt);
	vfprintf (stdout, fmt, argptr);
	va_end (argptr);
	fprintf (stdout, "\n");
}

void Con_Printf (char *fmt, ...)
{
	va_list	argptr;

	fprintf (stdout, "CONPrintf: ");
	va_start (argptr, fmt);
	vfprintf (stdout, fmt, argptr);
	va_end (argptr);
	fprintf (stdout, "\n");
}

void Con_DPrintf (char *fmt, ...)
{
	/* development printf: silent, like a non-developer build */
	(void)fmt;
}

void Host_Error (char *error, ...) { (void)error; Sys_Error ("Host_Error"); }
void Draw_BeginDisc (void) {}
void Draw_EndDisc (void) {}

/* ---- memory ---- */
void *Hunk_AllocName (int size, char *name)
{
	void *p;
	(void)name;
	p = calloc (1, (size_t)size);
	if (!p)
		Sys_Error ("Hunk_AllocName: out of memory");
	return p;
}

void *Hunk_Alloc (int size)
{
	return Hunk_AllocName (size, "hunk");
}

void *Hunk_TempAlloc (int size)
{
	return Hunk_Alloc (size);
}

void *Z_Malloc (int size)
{
	return Hunk_Alloc (size);
}

void Z_Free (void *ptr) { free (ptr); }

void *Cache_Alloc (cache_user_t *c, int size, char *name)
{
	(void)c; (void)name;
	return Hunk_Alloc (size);
}

void Cache_Free (cache_user_t *c) { (void)c; }
void Cache_Flush (void) {}

/* ---- filesystem (only reached by the file-loading parts of common.c,
       which the harness never calls; make them fail loudly) ---- */
int Sys_FileOpenRead (char *path, int *handle) { (void)path; (void)handle; Sys_Error ("stub Sys_FileOpenRead"); return -1; }
int Sys_FileOpenWrite (char *path) { (void)path; Sys_Error ("stub Sys_FileOpenWrite"); return -1; }
int Sys_FileRead (int handle, void *data, int count) { (void)handle; (void)data; (void)count; Sys_Error ("stub Sys_FileRead"); return 0; }
int Sys_FileWrite (int handle, void *data, int count) { (void)handle; (void)data; (void)count; Sys_Error ("stub Sys_FileWrite"); return 0; }
void Sys_FileSeek (int handle, int position) { (void)handle; (void)position; Sys_Error ("stub Sys_FileSeek"); }
int Sys_FileTime (char *path) { (void)path; return -1; }
void Sys_FileClose (int handle) { (void)handle; }
void Sys_mkdir (char *path) { (void)path; }

/* ---- cvars ---- */
void Cvar_RegisterVariable (cvar_t *cv) { (void)cv; }
void Cvar_Set (char *var_name, char *value) { (void)var_name; (void)value; }

/* ---- commands ---- */
void Cmd_AddCommand (char *cmd_name, xcommand_t function) { (void)cmd_name; (void)function; }
void Cmd_RemoveCommand (char *cmd_name) { (void)cmd_name; }

/* ---- globals the reference expects ---- */
quakeparms_t host_parms;
sizebuf_t net_message;