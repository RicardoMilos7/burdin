import { defineCollection } from 'astro:content';
import { glob } from 'astro/loaders';
import { z } from 'astro/zod';

export const collections = {
	docs: defineCollection({
		loader: glob({
			base: './src/content/docs',
			pattern: '**/*.{md,mdx}',
			generateId: ({ entry }) => entry.replace(/(\/index)?\.mdx?$/, ''),
		}),
		schema: z.object({ title: z.string(), description: z.string().optional() }),
	}),
	news: defineCollection({
		loader: glob({
			base: './src/content/news',
			pattern: '**/*.md',
		}),
		schema: z.object({
			title: z.string(),
			description: z.string(),
			date: z.coerce.date(),
			author: z.string().optional(),
			version: z.string().optional(),
		}),
	}),
};
