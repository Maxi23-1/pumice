declare module "virtual:lang/en" {
  const texts: Record<string, string>;
  export default texts;
}
declare module "virtual:langs" {
  export const languages: Record<string, () => Promise<{ default: Record<string, string> }>>;
}
